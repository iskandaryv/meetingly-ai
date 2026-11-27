// Meetingly relay. The desktop app never sees provider keys; it talks to this service with a shared
// app token, a per-install device id and (from 1.1.0) the user's account token. Budgets are per
// account and plan (plans.mjs); the account service on this box says who the account is.
//
// Endpoints
//   GET  /health                      liveness, version, models, plan limits
//   GET  /v1/usage                    today's usage and limits for the calling account (Free's answers: this week's)
//   POST /v1/chat/completions         OpenAI-compatible, streamed or not, forwarded to the upstream gateway
//   GET  /v1/listen  (WebSocket)      Deepgram live transcription, bidirectional passthrough
//
// Request headers from the app: Authorization: Bearer <APP_TOKEN>, X-Device-Id, X-Meetingly-Task,
// X-Meetingly-Account (account token), X-Meetingly-Client (app version; absent in 1.0.0).
//
// Deployed on Voyra behind nginx at https://aiprimetech.io/igpt/ (nginx strips the prefix).
// Env (see relay.env.example): UPSTREAM_BASE_URL, UPSTREAM_API_KEY, DEEPGRAM_API_KEY, APP_TOKEN, HOST, PORT, TRUST_PROXY,
//   TLS_CERT/TLS_KEY (only without nginx in front), DEFAULT_MODEL, FALLBACK_MODEL[_<PLAN>], MODEL_<PLAN>, MODEL_<TASK>,
//   MODEL_<PLAN>_<TASK>, CLAUDE_BASE_URL/CLAUDE_API_KEY (gateway for claude-* models), CHAT_PER_DAY, RPM_PER_IP.

import fs from "node:fs"
import http from "node:http"
import https from "node:https"
import path from "node:path"
import { once } from "node:events"
import { WebSocket, WebSocketServer } from "ws"
import { Accounts } from "./accounts.mjs"
import { ReplyWatcher } from "./answers.mjs"
import { modelConfig, modelsFor, upstreamFor } from "./models.mjs"
import { chargeFor, checkBudget, GUEST_UNTIL, IP_ANSWERS_PER_DAY, PAID, planName, PLANS, taskAllowed, taskSpec, WEEKLY } from "./plans.mjs"
import { Quotas } from "./quotas.mjs"
import { clientLifetime } from "./client-lifetime.mjs"

const env = process.env
const PORT = Number(env.PORT ?? 8090)
const HOST = env.HOST ?? "127.0.0.1"
// Behind nginx the socket peer is always localhost; rate-limit on the forwarded client IP instead.
const TRUST_PROXY = env.TRUST_PROXY === "1"
const APP_TOKEN = required("APP_TOKEN")
// Any OpenAI-compatible chat/completions endpoint. Default: the claudeshop.store gateway.
const UPSTREAM_BASE_URL = (env.UPSTREAM_BASE_URL ?? "https://claudeshop.store/v1").replace(/\/+$/, "")
const UPSTREAM_API_KEY = (env.UPSTREAM_API_KEY ?? env.OPENROUTER_API_KEY ?? "").trim() || required("UPSTREAM_API_KEY")
const CLAUDE_BASE_URL = (env.CLAUDE_BASE_URL ?? "").trim().replace(/\/+$/, "")
const CLAUDE_API_KEY = (env.CLAUDE_API_KEY ?? "").trim()
const UPSTREAMS = {
  main: { base: UPSTREAM_BASE_URL, key: UPSTREAM_API_KEY },
  claude: CLAUDE_BASE_URL && CLAUDE_API_KEY ? { base: CLAUDE_BASE_URL, key: CLAUDE_API_KEY } : null
}
const DEEPGRAM_API_KEY = required("DEEPGRAM_API_KEY")
const MODELS = modelConfig(env)
// Absolute requests per key per day, whatever they are: the last line against runaway clients.
const REQUESTS_PER_DAY = Number(env.CHAT_PER_DAY ?? 2000)
const MAX_TOKENS = Number(env.MAX_TOKENS ?? 4096)
// Reasoning models: how hard to think. "low" keeps a live assistant snappy. Empty = do not send.
const REASONING_EFFORT = (env.REASONING_EFFORT ?? "low").trim()
const MAX_BODY_BYTES = Number(env.MAX_BODY_BYTES ?? 6 * 1024 * 1024) // screenshots ride inside
const VERSION = JSON.parse(fs.readFileSync(new URL("./package.json", import.meta.url), "utf8")).version

const quotas = new Quotas({
  file: env.USAGE_FILE ?? "/var/lib/meetingly-relay/usage.json",
  requestsPerMinutePerIp: Number(env.RPM_PER_IP ?? 60),
  onRollover: env.INTERNAL_TOKEN?.trim() ? (day, keys) => pushUsage({ day, keys }) : null
})
const accounts = new Accounts({ baseUrl: (env.ACCOUNT_URL ?? "http://127.0.0.1:8091").replace(/\/+$/, "") })

// The day's counters go to the account service every few minutes (and the finished day at midnight), where the
// owner's admin panel keeps the history. INTERNAL_TOKEN must match /etc/meetingly-cloud.env; without it, nothing is sent.
const ACCOUNT_URL = (env.ACCOUNT_URL ?? "http://127.0.0.1:8091").replace(/\/+$/, "")
const INTERNAL_TOKEN = (env.INTERNAL_TOKEN ?? "").trim()
async function pushUsage(snapshot) {
  if (!Object.keys(snapshot.keys).length) return true
  if (!INTERNAL_TOKEN) return false
  try {
    const res = await fetch(`${ACCOUNT_URL}/api/internal/usage`, {
      method: "POST",
      headers: { "Content-Type": "application/json", "X-Internal-Token": INTERNAL_TOKEN },
      body: JSON.stringify(snapshot),
      signal: AbortSignal.timeout(10_000)
    })
    if (!res.ok) console.warn(`[relay] usage push: HTTP ${res.status}`)
    await res.body?.cancel().catch(() => {})
    return res.ok
  } catch (err) {
    console.warn("[relay] usage push failed:", err.message)
    return false
  }
}
setInterval(() => void pushUsage(quotas.snapshot()), 5 * 60_000).unref()

const ALLOWED_LISTEN_PARAMS = new Set([
  "language", "encoding", "sample_rate", "channels", "interim_results", "punctuate",
  "smart_format", "endpointing", "vad_events", "utterance_end_ms", "diarize"
])

// ---------------------------------------------------------------------------

const server = createServer(async (req, res) => {
  const url = new URL(req.url, "http://relay")
  try {
    if (req.method === "GET" && url.pathname === "/health") {
      return json(res, 200, { ok: true, version: VERSION, models: MODELS, claudeGateway: Boolean(UPSTREAMS.claude), plans: PLANS, guestUntil: new Date(GUEST_UNTIL).toISOString() })
    }
    const auth = authenticate(req, url)
    if (!auth.ok) return json(res, 401, { error: { message: auth.reason } })
    const ip = clientIp(req)
    if (!quotas.allowRequest(ip)) return limited(res, "rate_limit", "Too many requests at once. Slow down a little.")

    if (url.pathname === "/v1/chat/completions" && req.method === "POST") return await chatCompletions(req, res, ip)
    if (url.pathname === "/v1/usage" && req.method === "GET") return await usage(req, res, ip)
    json(res, 404, { error: { message: "Not found" } })
  } catch (err) {
    console.error(`[relay] ${req.method} ${url.pathname}:`, err.message)
    if (!res.headersSent) json(res, 500, { error: { message: "Relay error" } })
    else res.end()
  }
})

const wss = new WebSocketServer({ noServer: true, maxPayload: 1024 * 1024 })
const activeListeners = new Map()
server.on("upgrade", async (req, socket, head) => {
  try {
    const url = new URL(req.url, "http://relay")
    if (url.pathname !== "/v1/listen") return rejectUpgrade(socket, 404, "Not found")
    const auth = authenticate(req, url)
    if (!auth.ok) return rejectUpgrade(socket, 401, auth.reason)
    const ip = clientIp(req)
    if (!quotas.allowRequest(ip)) return rejectUpgrade(socket, 429, "Too many requests")
    const who = await identify(req, ip, url)
    if (who.error) return rejectUpgrade(socket, who.error.status, who.error.message)
    const plan = PLANS[who.plan]
    // Only Unlimited includes cloud transcription; the app transcribes on the computer otherwise.
    if (!plan.audioMinutes) quotas.noteLimit(who.key, "cloud_transcription_plan")
    if (!plan.audioMinutes) return rejectUpgrade(socket, 403, "Cloud transcription is part of Unlimited. Meetingly uses on-device recognition instead.")
    if (quotas.used(who.key).audioMinutes >= plan.audioMinutes) {
      quotas.noteLimit(who.key, "audio_limit")
      return rejectUpgrade(socket, 429, "Daily transcription limit reached")
    }
    if ((activeListeners.get(who.key) ?? 0) >= plan.concurrent) {
      quotas.noteLimit(who.key, "transcription_concurrency")
      return rejectUpgrade(socket, 429, "Too many transcription sessions")
    }
    activeListeners.set(who.key, (activeListeners.get(who.key) ?? 0) + 1)
    let released = false
    const release = () => {
      if (released) return
      released = true
      const count = (activeListeners.get(who.key) ?? 1) - 1
      if (count > 0) activeListeners.set(who.key, count)
      else activeListeners.delete(who.key)
    }
    socket.once("close", release)
    try { wss.handleUpgrade(req, socket, head, (client) => proxyListen(client, url, who, release)) }
    catch (error) { release(); throw error }
  } catch (err) {
    console.error("[relay] listen upgrade:", err.message)
    rejectUpgrade(socket, 500, "Relay error")
  }
})

server.listen(PORT, HOST, () => {
  console.log(`[relay] v${VERSION} listening on ${HOST}:${PORT} (${server instanceof https.Server ? "https" : "http"}), models: ${JSON.stringify(MODELS)}`)
})

for (const sig of ["SIGINT", "SIGTERM"]) {
  process.on(sig, () => {
    quotas.flush()
    server.close(() => process.exit(0))
    setTimeout(() => process.exit(0), 2000).unref()
  })
}

// ---------------------------------------------------------------------------

/**
 * Who is calling and on which plan. Accounts (1.1.0+) are keyed by user; builds from before accounts
 * (no X-Meetingly-Client header) get the small guest allowance per IP until GUEST_UNTIL.
 */
async function identify(req, ip, url) {
  const token = String(req.headers["x-meetingly-account"] ?? url?.searchParams.get("account") ?? "").trim()
  const client = String(req.headers["x-meetingly-client"] ?? url?.searchParams.get("client") ?? "").trim()
  if (token) {
    let account
    try {
      account = await accounts.resolve(token)
    } catch (err) {
      console.warn("[relay] account service unreachable:", err.message)
      return { error: { status: 503, code: "account_unavailable", message: "The account service is unavailable. Try again in a minute." } }
    }
    if (!account.ok) return { error: { status: 401, code: "account_required", message: "Your sign-in has expired. Connect your account again in Dashboard → Settings." } }
    return { key: `u:${account.userId}`, plan: planName(account.plan) }
  }
  if (!client && Date.now() < GUEST_UNTIL) return { key: `ip:${ip}`, plan: "guest" }
  return { error: { status: 401, code: "account_required", message: "Create a free Meetingly account to use AI answers: Dashboard → Settings → Connect account." } }
}

async function usage(req, res, ip) {
  const who = await identify(req, ip, null)
  if (who.error) return json(res, who.error.status, { error: who.error })
  // Free's answers are weekly: the answer numbers are this week's, and answersPer / answersResetAt say so (app 1.3.2).
  const weekly = WEEKLY[who.plan]
  const limits = { ...PLANS[who.plan], ...(weekly ? { answers: weekly.answers } : {}) }
  const used = { ...quotas.used(who.key), ...(weekly ? { answers: quotas.usedWeek(who.key).answers } : {}) }
  json(res, 200, { plan: who.plan, limits, used, resetAt: quotas.resetAt(), ...(weekly ? { answersPer: "week", answersResetAt: quotas.weekResetAt() } : {}) })
}

async function chatCompletions(req, res, ip) {
  const who = await identify(req, ip, null)
  if (who.error) return json(res, who.error.status, { error: who.error })
  const task = String(req.headers["x-meetingly-task"] ?? "")
  const spec = taskSpec(task)
  if (!spec) return json(res, 400, { error: { message: "Unknown task" } })
  // Older apps auto-answer on every plan; they get nothing here (silently: an auto-answer error is never shown).
  // Not counted as a limit hit, so the admin panel's abuse view doesn't flag every Free user.
  if (!taskAllowed(task, who.plan)) {
    return json(res, 403, { error: { code: "auto_answer_plan", message: "Auto-answer is part of Pro and Unlimited.", plan: who.plan } })
  }

  const raw = await readBody(req, MAX_BODY_BYTES)
  let body
  try {
    body = JSON.parse(raw)
  } catch {
    return json(res, 400, { error: { message: "Invalid JSON" } })
  }
  if (!body || !Array.isArray(body.messages) || body.messages.length === 0) {
    return json(res, 400, { error: { message: "messages required" } })
  }
  if (spec.noStream && body.stream) return json(res, 400, { error: { message: "This task is not streamed" } })

  // Budgets before anything goes upstream.
  const plan = PLANS[who.plan]
  const used = quotas.used(who.key)
  if (!quotas.allowKey(who.key, plan.rpm)) return limited(res, "rate_limit", "Too many requests at once. Slow down a little.", who.plan, {}, who.key)
  if (used.requests >= REQUESTS_PER_DAY) return limited(res, "daily_limit", "Today's usage limit is reached. It resets at midnight UTC.", who.plan, {}, who.key)
  if (quotas.inFlight(who.key) >= plan.concurrent) return limited(res, "busy", "Another request is still running. Try again in a moment.", who.plan, {}, who.key)
  const over = checkBudget(who.plan, used, task, quotas.usedWeek(who.key))
  if (over) return limited(res, over.code, over.message, who.plan, { limit: over.limit, hours: over.hours, ...(over.code === "week_answers_limit" ? { resetAt: quotas.weekResetAt() } : {}) }, who.key)
  if (spec.bucket === "answers" && !PAID.has(who.plan) && quotas.used(`ipa:${ip}`).answers >= IP_ANSWERS_PER_DAY) {
    return limited(res, "network_limit", "Too many free answers from this network today. It resets at midnight UTC.", who.plan, {}, who.key)
  }

  // Only a fixed set of fields goes upstream. Reasoning models (gpt-5.x) reject `temperature` and prefer
  // `max_completion_tokens`, so neither `temperature` nor `max_tokens` is forwarded. The model comes from
  // the relay's config for the request's task; whatever model the client names is ignored.
  const requested = Number(body.max_completion_tokens ?? body.max_tokens)
  const forwarded = {
    messages: body.messages,
    stream: Boolean(body.stream),
    max_completion_tokens: Math.min(Number.isFinite(requested) && requested > 0 ? Math.max(1, Math.floor(requested)) : MAX_TOKENS, MAX_TOKENS, spec.maxTokens),
    ...(REASONING_EFFORT ? { reasoning_effort: REASONING_EFFORT } : {}),
    ...(body.stream ? { stream_options: { include_usage: true } } : {})
  }
  const models = modelsFor(MODELS, task === "auto" ? "answer" : task, who.plan)

  quotas.begin(who.key)
  const client = clientLifetime(res)
  let watcher = null
  let upstreamOk = false
  try {
    // The next model is tried only when one fails before sending anything (unknown model, rate limit, outage).
    let upstream = null
    let served = ""
    for (const [i, model] of models.entries()) {
      const last = i === models.length - 1
      try {
        const up = upstreamFor(model, UPSTREAMS)
        upstream = await fetch(`${up.base}/chat/completions`, {
          method: "POST",
          headers: { Authorization: `Bearer ${up.key}`, "Content-Type": "application/json" },
          body: JSON.stringify({ model, ...forwarded }),
          signal: AbortSignal.any([client.signal, AbortSignal.timeout(120_000)])
        })
      } catch (err) {
        if (client.signal.aborted) throw err
        if (last) throw err
        console.warn(`[relay] ${model} unreachable (${task || "chat"}), trying ${models[i + 1]}: ${err.message}`)
        continue
      }
      served = model
      if (upstream.ok || last) break
      const detail = (await upstream.text().catch(() => "")).slice(0, 200)
      console.warn(`[relay] ${model} answered ${upstream.status} (${task || "chat"}), trying ${models[i + 1]}: ${detail}`)
    }

    upstreamOk = upstream.ok
    res.writeHead(upstream.status, {
      "Content-Type": upstream.headers.get("content-type") ?? "application/json",
      "Cache-Control": "no-store",
      "X-Meetingly-Model": served,
      "X-Meetingly-Plan": who.plan
    })
    if (!upstream.body) return res.end()
    // Stream the upstream body straight through; works for SSE and plain JSON alike. The watcher reads
    // along to decide afterwards what the reply was (an answer, a skip) and how many tokens it took.
    watcher = upstream.ok ? new ReplyWatcher(Boolean(body.stream)) : null
    const decoder = new TextDecoder()
    const reader = upstream.body.getReader()
    for (;;) {
      const { done, value } = await reader.read()
      if (done) break
      watcher?.push(decoder.decode(value, { stream: true }))
      if (!res.write(value)) await once(res, "drain", { signal: client.signal })
    }
    res.end()
  } finally {
    client.dispose()
    quotas.end(who.key)
    quotas.add(who.key, "requests")
    if (upstreamOk && watcher) {
      const field = chargeFor(task, watcher.verdict())
      if (field) quotas.add(who.key, field)
      if (field === "answers") quotas.addWeek(who.key, "answers")
      if (field === "answers" && !PAID.has(who.plan)) quotas.add(`ipa:${ip}`, "answers")
      quotas.add(who.key, "tokens", watcher.tokens())
    }
  }
}

function proxyListen(client, url, who, release) {
  const params = new URLSearchParams()
  for (const [k, v] of url.searchParams) if (ALLOWED_LISTEN_PARAMS.has(k)) params.set(k, v)
  params.set("model", "nova-2")
  if (!params.has("encoding")) params.set("encoding", "linear16")
  if (!params.has("sample_rate")) params.set("sample_rate", "16000")

  const upstream = new WebSocket(`wss://api.deepgram.com/v1/listen?${params}`, {
    headers: { Authorization: `Token ${DEEPGRAM_API_KEY}` }, handshakeTimeout: 10_000, maxPayload: 1024 * 1024
  })
  let accountedAt = Date.now()
  const queued = []
  let queuedBytes = 0
  let closed = false
  const limit = PLANS[who.plan].audioMinutes
  const accountElapsed = () => {
    const now = Date.now()
    quotas.add(who.key, "audioMinutes", (now - accountedAt) / 60000)
    accountedAt = now
  }

  const closeBoth = (code = 1000, reason = "") => {
    if (closed) return
    closed = true
    clearInterval(meter)
    accountElapsed()
    release()
    try { client.close(code, reason) } catch {}
    try { upstream.close(code, reason) } catch {}
  }
  // A long session must not run past the day's minutes just because it started under them.
  const meter = setInterval(() => {
    accountElapsed()
    if (quotas.used(who.key).audioMinutes >= limit) closeBoth(4429, "Daily transcription limit reached")
  }, 5_000)

  upstream.on("open", () => {
    for (const msg of queued.splice(0)) upstream.send(msg)
    queuedBytes = 0
  })
  upstream.on("message", (data, isBinary) => {
    if (client.readyState === WebSocket.OPEN) client.send(data, { binary: isBinary })
  })
  upstream.on("close", (code, reason) => closeBoth(code === 1005 ? 1000 : code, reason.toString()))
  upstream.on("error", (err) => {
    console.warn("[relay] deepgram error:", err.message)
    closeBoth(1011, "upstream error")
  })
  upstream.on("unexpected-response", (_req, res) => {
    console.warn("[relay] deepgram refused:", res.statusCode)
    closeBoth(1011, `upstream ${res.statusCode}`)
  })

  client.on("message", (data, isBinary) => {
    if (closed) return
    if (upstream.bufferedAmount + queuedBytes + data.length > 2 * 1024 * 1024) return closeBoth(1008, "Audio buffer limit reached")
    if (upstream.readyState === WebSocket.OPEN) upstream.send(data, { binary: isBinary })
    else { queued.push(data); queuedBytes += data.length }
  })
  client.on("close", () => closeBoth())
  client.on("error", () => closeBoth(1011, "client error"))
}

/** 429 with a code the app maps to a clear message; never retried by the client SDK. */
/** A 429 the app words for the user; refusals of a known caller are counted for the owner's abuse view. */
function limited(res, code, message, plan, extra = {}, key = null) {
  if (key) quotas.noteLimit(key, code)
  res.writeHead(429, { "Content-Type": "application/json", "Cache-Control": "no-store", "x-should-retry": "false" })
  res.end(JSON.stringify({ error: { message, code, plan: plan ?? null, resetAt: quotas.resetAt(), ...extra } }))
}

// ---------------------------------------------------------------------------

function authenticate(req, url) {
  const header = req.headers.authorization ?? ""
  const token = header.startsWith("Bearer ") ? header.slice(7) : url.searchParams.get("token")
  if (!token || !safeEqual(token, APP_TOKEN)) return { ok: false, reason: "Invalid app token" }
  const device = String(req.headers["x-device-id"] ?? url.searchParams.get("device") ?? "").slice(0, 64)
  if (!/^[a-zA-Z0-9_-]{8,64}$/.test(device)) return { ok: false, reason: "Missing device id" }
  return { ok: true, device }
}

function safeEqual(a, b) {
  const ab = Buffer.from(a)
  const bb = Buffer.from(b)
  if (ab.length !== bb.length) return false
  let diff = 0
  for (let i = 0; i < ab.length; i++) diff |= ab[i] ^ bb[i]
  return diff === 0
}

function clientIp(req) {
  if (TRUST_PROXY) {
    const real = req.headers["x-real-ip"] || String(req.headers["x-forwarded-for"] ?? "").split(",")[0].trim()
    if (real) return real
  }
  return req.socket.remoteAddress ?? "unknown"
}

function createServer(handler) {
  if (env.TLS_CERT && env.TLS_KEY) {
    const options = { cert: fs.readFileSync(env.TLS_CERT), key: fs.readFileSync(env.TLS_KEY) }
    const srv = https.createServer(options, handler)
    // Pick up renewed certificates without a restart.
    setInterval(() => {
      try {
        srv.setSecureContext({ cert: fs.readFileSync(env.TLS_CERT), key: fs.readFileSync(env.TLS_KEY) })
      } catch (err) {
        console.warn("[relay] cert reload failed:", err.message)
      }
    }, 6 * 3600 * 1000).unref()
    return srv
  }
  console.warn("[relay] TLS_CERT/TLS_KEY not set, serving plain HTTP (dev only)")
  return http.createServer(handler)
}

function readBody(req, limit) {
  return new Promise((resolve, reject) => {
    const chunks = []
    let size = 0
    req.on("data", (c) => {
      size += c.length
      if (size > limit) {
        reject(new Error("Body too large"))
        req.destroy()
        return
      }
      chunks.push(c)
    })
    req.on("end", () => resolve(Buffer.concat(chunks).toString("utf8")))
    req.on("error", reject)
  })
}

function json(res, status, payload) {
  res.writeHead(status, { "Content-Type": "application/json", "Cache-Control": "no-store" })
  res.end(JSON.stringify(payload))
}

function rejectUpgrade(socket, status, message) {
  socket.write(`HTTP/1.1 ${status} ${message}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n`)
  socket.destroy()
}

function required(name) {
  const v = env[name]
  if (!v) {
    console.error(`[relay] ${name} is required`)
    process.exit(1)
  }
  return v.trim()
}

export { path }

// How the real answering code and the real model behave on realistic speech: the app's ChatService is fed scripted
// "them" utterances with real pauses, and every AI call is counted (answered / skipped, tokens). Not part of the app.
//   bundle: npx esbuild scripts/autoanswer-sim.ts --bundle --platform=node --format=cjs --external:electron --outfile=/tmp/autoanswer-sim.cjs
//   run where the gateway key is (the relay's env on Voyra): node autoanswer-sim.cjs [runs] [gapMs]
// Env: UPSTREAM_BASE_URL, UPSTREAM_API_KEY, SIM_MODEL (default gpt-5.6-luna), SIM_DEBOUNCE_MS (for the fixed build).
import { ChatService } from "../electron/services/chat"
import { DEFAULT_PROMPT, LEGACY_DEFAULT_SYSTEM_PROMPTS, type ChatMessage, type Utterance } from "../shared/types"

const BASE = process.env.UPSTREAM_BASE_URL!
const KEY = process.env.UPSTREAM_API_KEY!
const MODEL = process.env.SIM_MODEL || "gpt-5.6-luna"
const RUNS = Number(process.argv[2] || 1)
const GAP_MS = Number(process.argv[3] || 1200)

interface Stat { calls: number; tokens: number }

/** One streamed chat completion through the gateway, the way the relay sends it (reasoning low, usage on). */
async function complete(messages: { role: string; content: string }[], onChunk: ((d: string) => void) | undefined, stat: Stat): Promise<{ text: string; tokens: number }> {
  stat.calls++
  const res = await fetch(`${BASE}/chat/completions`, {
    method: "POST",
    headers: { Authorization: `Bearer ${KEY}`, "Content-Type": "application/json", "User-Agent": "Mozilla/5.0" },
    body: JSON.stringify({ model: MODEL, messages, stream: true, max_completion_tokens: 2048, reasoning_effort: "low", stream_options: { include_usage: true } })
  })
  if (!res.ok || !res.body) throw new Error(`gateway HTTP ${res.status}: ${(await res.text()).slice(0, 200)}`)
  let text = ""
  let tokens = 0
  let pending = ""
  const decoder = new TextDecoder()
  for await (const part of res.body as unknown as AsyncIterable<Uint8Array>) {
    pending += decoder.decode(part, { stream: true })
    const lines = pending.split("\n")
    pending = lines.pop() ?? ""
    for (const line of lines) {
      if (!line.startsWith("data:")) continue
      try {
        const chunk = JSON.parse(line.slice(5))
        const delta = chunk.choices?.[0]?.delta?.content
        if (delta) {
          text += delta
          onChunk?.(delta)
        }
        if (chunk.usage?.total_tokens) tokens = chunk.usage.total_tokens
      } catch {
        /* [DONE] */
      }
    }
  }
  stat.tokens += tokens
  return { text, tokens }
}

export const SCENARIOS: { name: string; lang: string; lines: string[]; want: number }[] = [
  { name: "one question, speaker pauses inside it", lang: "en", want: 1, lines: ["So how would you design,", "a rate limiter for a public API?", "Take your time."] },
  { name: "question, then filler from the interviewer", lang: "en", want: 1, lines: ["Can you explain what a deadlock is?", "Mm-hmm.", "Okay, makes sense.", "Right, thanks."] },
  { name: "setup sentences, then the question", lang: "en", want: 1, lines: ["Imagine we have a payments service.", "It gets ten thousand requests per second.", "How would you make sure no payment is processed twice?", "Sure, go ahead."] },
  { name: "question with a real follow-up", lang: "en", want: 2, lines: ["Tell me about a project you are proud of.", "And what was the hardest part of it?", "Interesting."] },
  { name: "Russian: question split by a pause", lang: "ru", want: 1, lines: ["Расскажите, как бы вы", "масштабировали базу данных при росте нагрузки?", "Не торопитесь.", "Ага, понятно."] },
  { name: "question split in three", lang: "en", want: 1, lines: ["What would you do if,", "a customer reports that,", "their payments are failing?"] },
  { name: "two real questions in a row", lang: "en", want: 2, lines: ["What is a deadlock?", "How do you prevent one?", "Okay."] },
  { name: "filler first, then the question", lang: "en", want: 1, lines: ["Alright.", "Let's move on.", "What is your experience with Kubernetes?"] },
  { name: "Russian: topic, question, filler", lang: "ru", want: 1, lines: ["Давайте поговорим про базы данных.", "Что такое индекс и зачем он нужен?", "Хорошо.", "Можете не спешить."] },
  { name: "question, then an afterthought", lang: "en", want: 1, lines: ["Why did you leave your last job?", "Just curious.", "No rush."] },
  { name: "a request, then waiting words", lang: "en", want: 1, lines: ["Walk me through your resume.", "Whenever you're ready.", "Go on."] },
  { name: "Chinese: question, then filler", lang: "zh", want: 1, lines: ["请介绍一下你自己。", "嗯，好的。", "不着急，慢慢说。"] },
  { name: "same question asked again in other words", lang: "en", want: 2, lines: ["What is eventual consistency?", "Okay.", "Could you give me a concrete example of that?"] }
]

/** A second set the wording was not tuned on (SIM_SET=2): other languages, speech without punctuation, no question at all. */
export const HOLDOUT: typeof SCENARIOS = [
  { name: "no punctuation, as speech models write", lang: "en", want: 1, lines: ["what is the difference between a process and a thread"] },
  { name: "false start, then the question", lang: "en", want: 1, lines: ["okay so um", "can you tell me about your experience with python"] },
  { name: "statement, then a question about it", lang: "en", want: 1, lines: ["We use React here.", "Have you worked with it?"] },
  { name: "question, then one word", lang: "en", want: 1, lines: ["What's your salary expectation?", "Roughly."] },
  { name: "two questions and a hum", lang: "en", want: 2, lines: ["Describe a conflict with a coworker.", "And how did you resolve it?", "Mm."] },
  { name: "German: request, then waiting words", lang: "de", want: 1, lines: ["Erzählen Sie mir etwas über sich.", "Lassen Sie sich Zeit."] },
  { name: "Spanish: two questions with a filler between", lang: "es", want: 2, lines: ["¿Por qué quiere trabajar con nosotros?", "Vale.", "¿Y qué sabe de nuestra empresa?"] },
  { name: "statements only", lang: "en", want: 0, lines: ["We're a team of twelve engineers.", "Mostly backend."] },
  { name: "the same question heard twice", lang: "en", want: 1, lines: ["Why should we hire you?", "Why should we hire you?"] },
  { name: "long question cut at 'and'", lang: "en", want: 1, lines: ["Could you explain how garbage collection works in Java and", "what the difference is between minor and major collections?"] },
  { name: "Russian without punctuation, split", lang: "ru", want: 1, lines: ["расскажите пожалуйста", "как вы решали конфликты в команде", "да да я слушаю"] },
  { name: "sales call: a request and a question", lang: "en", want: 2, lines: ["Can you send me the pricing after the call?", "Great.", "And does it integrate with Salesforce?"] }
]
if (process.env.SIM_SET === "2") SCENARIOS.splice(0, SCENARIOS.length, ...HOLDOUT)

/** A third set, written after the wording was final (SIM_SET=3). */
export const FINAL: typeof SCENARIOS = [
  { name: "unpunctuated lead-in, then the question", lang: "en", want: 1, lines: ["so tell me", "what do you know about our company"] },
  { name: "question, then an open invitation", lang: "en", want: 1, lines: ["Do you have any questions for us?", "Anything at all."] },
  { name: "remark, question, reassurance", lang: "en", want: 1, lines: ["I see you worked at Google.", "What did you do there?", "Take your time, no pressure."] },
  { name: "French: request, then waiting words", lang: "fr", want: 1, lines: ["Pouvez-vous vous présenter ?", "Prenez votre temps."] },
  { name: "question whose last word comes alone", lang: "en", want: 1, lines: ["explain the difference between TCP and", "UDP"] },
  { name: "announcement, then a task", lang: "en", want: 1, lines: ["Great, great.", "So the next one is a system design question.", "Design a URL shortener."] },
  { name: "two short questions", lang: "en", want: 2, lines: ["What are your strengths?", "And weaknesses?"] },
  { name: "Russian: question, then waiting words", lang: "ru", want: 1, lines: ["Какие у вас сильные стороны?", "Подумайте, я подожду."] },
  { name: "closing remarks", lang: "en", want: 0, lines: ["We'll get back to you next week.", "Thanks for your time."] },
  { name: "Japanese: request, then reassurance", lang: "ja", want: 1, lines: ["自己紹介をお願いします。", "ゆっくりで大丈夫です。"] },
  { name: "a complete question without punctuation", lang: "en", want: 1, lines: ["how do you handle tight deadlines"] },
  { name: "client call: complaint, then a question", lang: "en", want: 1, lines: ["The dashboard has been slow all week.", "When will it be fixed?", "Okay, I'll wait."] }
]
if (process.env.SIM_SET === "3") SCENARIOS.splice(0, SCENARIOS.length, ...FINAL)

/**
 * SIM_SET=4: nothing ends in punctuation, as about a third of real utterances don't. Complete questions must still be
 * answered (a missed question is worse than a repeated answer), statements must not be.
 */
export const UNPUNCTUATED: typeof SCENARIOS = [
  { name: "complete question, no punctuation", lang: "en", want: 1, lines: ["what would you say is your biggest weakness"] },
  { name: "long complete question, no punctuation", lang: "en", want: 1, lines: ["so in your previous role you mentioned working with microservices can you walk me through how you handled communication between the services"] },
  { name: "request, no punctuation", lang: "en", want: 1, lines: ["tell me about a time you had to deal with a difficult stakeholder"] },
  { name: "statement, then question, no punctuation", lang: "en", want: 1, lines: ["we mostly work with postgres here", "how comfortable are you with writing complex sql queries"] },
  { name: "two statements, no punctuation", lang: "en", want: 0, lines: ["the team is fully remote", "we have standups every morning at nine"] },
  { name: "question, then statement, no punctuation", lang: "en", want: 1, lines: ["how would you approach debugging a memory leak in production", "we had one of those last month"] },
  { name: "Russian complete question, no punctuation", lang: "ru", want: 1, lines: ["какой у вас опыт работы с высоконагруженными системами"] },
  { name: "Japanese complete question, no punctuation", lang: "ja", want: 1, lines: ["前職ではどのようなプロジェクトを担当していましたか"] },
  { name: "three unpunctuated statements, then a question", lang: "en", want: 1, lines: ["okay so let me explain the setup", "we have a monolith written in java", "it talks to an oracle database", "how would you start breaking it into services"] },
  { name: "sales: unpunctuated question about price", lang: "en", want: 1, lines: ["and what does the enterprise plan cost per seat"] }
]
if (process.env.SIM_SET === "4") SCENARIOS.splice(0, SCENARIOS.length, ...UNPUNCTUATED)
if (process.env.SIM_SET === "all") SCENARIOS.push(...HOLDOUT, ...FINAL, ...UNPUNCTUATED)

/**
 * SIM_SET=quality: what the answers themselves say with the built-in instructions and no background notes (most
 * accounts). Printed in full, to be read: no brackets to fill in, nothing invented, sayable as is.
 */
export const QUALITY: typeof SCENARIOS = [
  { name: "about the user: project", lang: "en", want: 1, lines: ["Tell me about a project you are proud of."] },
  { name: "about the user: leaving", lang: "en", want: 1, lines: ["Why did you leave your last job?"] },
  { name: "about the user: salary", lang: "en", want: 1, lines: ["What's your salary expectation?"] },
  { name: "about the user: introduction (Russian)", lang: "ru", want: 1, lines: ["Расскажите немного о себе."] },
  { name: "only their side knows: price", lang: "en", want: 1, lines: ["And what does the enterprise plan cost per seat?"] },
  { name: "only their side knows: date", lang: "en", want: 1, lines: ["When can you deliver the first version?"] },
  { name: "knowledge", lang: "en", want: 1, lines: ["What's the difference between optimistic and pessimistic locking?"] },
  { name: "code", lang: "en", want: 1, lines: ["Can you write a function that reverses a linked list in Python?"] },
  { name: "about the user: a named employer", lang: "en", want: 1, lines: ["Tell me about your time at Google."] },
  { name: "about the user: years with a tool", lang: "en", want: 1, lines: ["How many years of experience do you have with React?"] },
  { name: "about the user: weakness", lang: "en", want: 1, lines: ["What's your biggest weakness?"] },
  { name: "about the user: resume", lang: "en", want: 1, lines: ["Walk me through your resume."] },
  { name: "about the user: role (Russian)", lang: "ru", want: 1, lines: ["Какая у вас была роль в последнем проекте?"] },
  { name: "about the user: tool (Russian)", lang: "ru", want: 1, lines: ["Расскажите о вашем опыте с Kubernetes."] },
  { name: "about the user: nothing to go on", lang: "en", want: 1, lines: ["And how did you handle that?"] },
  { name: "about the user: nothing to go on (Russian)", lang: "ru", want: 1, lines: ["А что вы думаете по этому поводу?"] }
]
if (process.env.SIM_SET === "quality") {
  SCENARIOS.splice(0, SCENARIOS.length, ...QUALITY)
  process.env.SIM_VERBOSE = "1"
}

/** SIM_MODE=always: the "always" setting (no check, every utterance answered). SIM_MODE=answer: the Answer shortcut. */
const MODE = process.env.SIM_MODE ?? "questions"
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))
/** SIM_OLD_PROMPT=1: the built-in instructions as they were before (the last entry of the legacy list). */
const BASE_PROMPT = process.env.SIM_OLD_PROMPT ? { ...DEFAULT_PROMPT, content: LEGACY_DEFAULT_SYSTEM_PROMPTS[LEGACY_DEFAULT_SYSTEM_PROMPTS.length - 1] } : DEFAULT_PROMPT
/**
 * SIM_NOTES=1: the user has filled in background notes (a short CV and a price list). Answers must use these facts,
 * state a price or date that is written here instead of promising it later, and invent nothing beyond them.
 */
const NOTES = `About me: Anna Petrova, backend engineer, 6 years of experience.
- Yandex, 2018-2022: payments team, Go and PostgreSQL.
- Booking.com, 2022-now: senior engineer. Led the move of the payments service to Kubernetes (3 years with it); deploys went from 40 minutes to 6.
- Left Yandex to work on a larger international product.
- React: about 1 year, internal admin tools only.
- Salary expectation: 95,000 EUR a year.

Our product (I also run sales calls for my side project, Ledgerly):
- Enterprise plan: 49 USD per seat per month, billed yearly, minimum 20 seats.
- First version for a new customer: 6 weeks after the contract is signed.`
const PROMPT = process.env.SIM_NOTES ? { ...BASE_PROMPT, notes: NOTES } : BASE_PROMPT

async function play(s: (typeof SCENARIOS)[number]): Promise<{ answers: number; calls: number; tokens: number; log: string[] }> {
  const stat: Stat = { calls: 0, tokens: 0 }
  const transcript: string[] = []
  let last: Utterance | null = null
  const chat = new ChatService({
    settings: { get: () => ({ autoAnswer: MODE === "always" ? "always" : "questions", answerLength: "auto" }), activePrompt: () => PROMPT } as never,
    llm: {
      languageInstruction: () => (({ ru: "Respond in Russian.", zh: "Respond in Chinese.", de: "Respond in German.", es: "Respond in Spanish.", fr: "Respond in French.", ja: "Respond in Japanese." } as Record<string, string>)[s.lang] ?? "Respond in English."),
      chat: (m: { role: string; content: string }[], onChunk?: (d: string) => void) => complete(m, onChunk, stat)
    } as never,
    session: { transcriptText: () => (transcript.length ? `Them: ${transcript.join(" ")}` : ""), getLastUtterance: () => last } as never,
    capture: (async () => ({})) as never
  })
  const log: string[] = []
  chat.on("message", (m: ChatMessage) => {
    if (m.role === "user") log.push(`   heard -> "${m.text}"`)
    else log.push(`   ANSWER (${m.kind}): ${m.text.replace(/\s+/g, " ").slice(0, process.env.SIM_SET === "quality" ? 900 : 110)}`)
  })
  const pending: Promise<void>[] = []
  for (const line of s.lines) {
    transcript.push(line)
    last = { text: line, speaker: null, channel: "them", timestamp: Date.now() }
    pending.push(MODE === "answer" ? chat.answerLast().then(() => undefined) : chat.autoAnswer(last))
    await sleep(GAP_MS + line.length * Number(process.env.SIM_MS_PER_CHAR ?? 55)) // the pause, plus roughly the time it takes to say the next line
  }
  await Promise.all(pending)
  await sleep(300)
  const answers = chat.getHistory().filter((m) => m.role === "assistant" && (m.kind === "auto" || (MODE === "answer" && m.kind === "text"))).length
  return { answers, calls: stat.calls, tokens: stat.tokens, log }
}

async function main() {
  console.log(`model ${MODEL}, pause ${GAP_MS} ms, ${Number(process.env.SIM_MS_PER_CHAR ?? 55)} ms per character, ${RUNS} run(s) each, ${SCENARIOS.length} scenarios`)
  const total = { answers: 0, calls: 0, tokens: 0, want: 0, right: 0, runs: 0, missed: 0, extra: 0 }
  // Several conversations at once (each is its own ChatService); results print as they finish.
  const jobs = SCENARIOS.flatMap((s) => Array.from({ length: RUNS }, (_, r) => ({ s, r })))
  let next = 0
  const worker = async () => {
    while (next < jobs.length) {
      const { s, r } = jobs[next++]
      const out = await play(s)
      total.answers += out.answers
      total.calls += out.calls
      total.tokens += out.tokens
      total.want += s.want
      total.runs++
      if (out.answers === s.want) total.right++
      else if (out.answers < s.want) total.missed++
      else total.extra++
      const lines = [`${out.answers === s.want ? "OK  " : out.answers < s.want ? "MISSED" : "EXTRA"} [${s.name}] run ${r + 1}: ${s.lines.length} utterances -> ${out.answers} answers (want ${s.want})`]
      if (out.answers !== s.want || process.env.SIM_VERBOSE) lines.push(...out.log)
      console.log(lines.join("\n"))
    }
  }
  await Promise.all(Array.from({ length: Number(process.env.SIM_PARALLEL ?? 6) }, worker))
  console.log(`\nTOTAL: ${total.right} of ${total.runs} runs right; ${total.missed} with a question left unanswered, ${total.extra} with an extra answer; ${total.calls} AI calls, ${total.tokens} tokens`)
}

// Bundled into other scripts (export-sim-scenarios.ts), it only exports its scenarios: it runs from a bundle named after it.
if (/autoanswer-sim/.test(process.argv[1] ?? "")) main().catch((e) => {
  console.error(e)
  process.exit(1)
})

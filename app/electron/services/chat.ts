import { EventEmitter } from "node:events"
import { ANSWER_FORMAT, ANSWER_LENGTHS, type ChatMessage, type Prompt, type ScreenshotResult, type Settings, type Utterance } from "../../shared/types"
import type { Capture } from "./capture"
import { describeRelayError, type Llm, type LlmMessage } from "./llm"
import type { RecordingSession } from "./session"
import type { SettingsStore } from "./settings"
import { t } from "../../shared/i18n"

interface Deps {
  settings: SettingsStore
  llm: Llm
  session: RecordingSession
  capture: () => Promise<Capture>
  /** Hide / restore the app's own windows around a capture when they are not content-protected. */
  hideForCapture?: () => () => void
  /** Whether hands-free answering is available now (Pro, Unlimited or the user's own key); always, when not given. */
  canAutoAnswer?: () => boolean
}

const MAX_HISTORY = 40
const HISTORY_IN_PROMPT = 12
const TRANSCRIPT_IN_PROMPT = 4000
/** Utterances shorter than this (letters and digits) are never sent: "ok", "да", "yeah". */
const AUTO_ANSWER_MIN_LETTERS = 4
/** The same words heard again within this time of their answer are not answered a second time. */
const REPEAT_WINDOW_MS = 120_000
/** A half-sentence waits this long for its rest; after that the next utterance is a new one. */
const FRAGMENT_JOIN_MS = 20_000
/** At most this many utterances are joined into one check. */
const FRAGMENT_MAX_PARTS = 4
/** Joined half-sentences keep at most this much of their end. */
const FRAGMENT_MAX_CHARS = 600
/** A failing hands-free check is reported again after this long, if it still fails for the same reason. */
const PROBE_FAILURE_REPEAT_MS = 5 * 60_000
/** Relay refusals that stop every check until something changes (a limit resets, the user signs in): said at once. */
const PROBE_STOP_CODES = new Set(["answers_limit", "week_answers_limit", "daily_limit", "listening_limit", "network_limit", "account_required"])
/** Server or network trouble is said only after this many checks failed in a row. */
const PROBE_FAILURES_BEFORE_NOTICE = 3
/** A finished sentence in any script: . ? ! … and their full-width forms, before closing quotes or brackets. */
const SENTENCE_END = /[.?!…。？！]["'»”’)\]]*$/

const SCREENSHOT_PROMPT =
  "This is the user's current screen. Describe what matters and help with it: if it shows a question or a task, " +
  "answer or solve it directly; if it shows code, explain or fix it; otherwise summarize what is on screen briefly."

/**
 * Conversation state lives here, in the main process, so every window sees
 * the same history and the LLM context is assembled in one place.
 *
 * Events: "message" (ChatMessage), "chunk" ({id,text}), "busy" (boolean), "cleared", "auto-answer" (ChatMessage)
 */
export class ChatService extends EventEmitter {
  private history: ChatMessage[] = []
  /** A visible reply or screen analysis is in flight: the UI shows it and user actions wait for it. */
  private busy = false
  /** An auto-answer check still deciding whether to answer. Invisible; a user action cancels it. */
  private probe: { superseded: boolean; abort: AbortController } | null = null
  private draining = false
  /** Utterances waiting to be checked; joined, so a question split by a pause stays whole. */
  private queued: string | null = null
  /** What the last hands-free or Answer-now answer was for, so the same words heard again aren't answered twice. */
  private answered: { words: string; at: number } | null = null
  /**
   * The last utterance checked broke off mid-sentence and got no answer. What is heard next (soon after, however
   * short) is its rest, and the two are checked as one: "explain the difference between TCP and" + "UDP".
   */
  private fragment: { text: string; at: number; parts: number } | null = null
  /** How many utterances the text being checked now was joined from. */
  private parts = 1
  /** The check that just ended was answered by the AI with "no answer needed" (not overridden, not failed). */
  private modelSkipped = false
  /** The last failure of a hands-free check the user was told about, and how many checks failed in a row. */
  private probeFailure: { text: string; at: number } | null = null
  private probeFailures = 0
  /** A check is running on an utterance that broke off mid-sentence: a short utterance heard meanwhile may be its rest. */
  private checkingUnfinished = false

  constructor(private readonly deps: Deps) {
    super()
  }

  /** A visible reply or screen analysis is running; new asks are ignored until it ends. */
  get isBusy(): boolean {
    return this.busy
  }

  getHistory(): ChatMessage[] {
    return [...this.history]
  }

  clear(): void {
    this.history = []
    this.resetHeard()
    this.emit("cleared")
  }

  /** `prompt`, when given, is what the model gets while chat shows `text` (quick actions). */
  async send(text: string, opts: { prompt?: string } = {}): Promise<void> {
    const trimmed = text.trim()
    if (!trimmed || this.busy) return
    this.supersedeProbe()
    this.push({ role: "user", kind: "text", text: trimmed })
    await this.reply(opts.prompt?.trim() || trimmed, "text")
    this.drainSoon()
  }

  /**
   * Hands-free answering, called for every finished utterance while listening. The model
   * decides whether it calls for an answer ("questions" mode) and answers in the same call;
   * when it does not, nothing appears in chat. "always" answers every utterance. The user's
   * own speech (microphone channel) is context only and never answered.
   */
  async autoAnswer(utterance: Utterance): Promise<void> {
    if (this.deps.settings.get().autoAnswer === "off" || this.deps.canAutoAnswer?.() === false) return
    if (utterance.channel === "you") return
    const text = utterance.text.trim()
    // A very short utterance is only worth anything as the rest of a half-sentence: one already left unanswered, or one
    // being checked right now (then it waits, and drain() decides once that check is done).
    if (!text || (letterCount(text) < AUTO_ANSWER_MIN_LETTERS && !this.heldFragment() && !this.checkingUnfinished)) return
    if (this.justAnswered(text)) return
    this.queued = this.queued ? `${this.queued} ${text}` : text
    await this.drain()
  }

  /** The very words just answered, heard again (said twice, or the same audio transcribed twice): the answer is on screen. */
  private justAnswered(text: string): boolean {
    return Boolean(this.answered && this.answered.words === wordsOf(text) && Date.now() - this.answered.at < REPEAT_WINDOW_MS)
  }

  /** The unanswered half-sentence still waiting for its rest, if it was heard recently enough. */
  private heldFragment(): string | null {
    return this.fragment && Date.now() - this.fragment.at < FRAGMENT_JOIN_MS ? this.fragment.text : null
  }

  /** "Answer now": the last thing heard, always answered. */
  async answerLast(): Promise<boolean> {
    const last = this.deps.session.getLastUtterance()
    if (!last || this.busy) return false
    this.supersedeProbe()
    // What waits to be checked is this utterance or older: answering it now covers it, so it isn't sent again after.
    this.queued = null
    this.fragment = null
    await this.answerUtterance(last.text.trim(), false)
    this.drainSoon()
    return true
  }

  async screenshot(prompt?: string): Promise<ScreenshotResult> {
    if (this.busy) throw new Error(t("Wait for the current answer to finish."))
    this.supersedeProbe()
    this.setBusy(true)
    const restore = this.deps.hideForCapture?.()
    try {
      const shot = await this.deps.capture()
      restore?.()
      const { text, tokens } = await this.deps.llm.vision(shot.base64, prompt?.trim() || SCREENSHOT_PROMPT, this.systemPrompt())
      this.push({ role: "assistant", kind: "screenshot", text: text || t("(no description)") })
      return { text, tokens, dimensions: `${shot.width}x${shot.height}` }
    } catch (err) {
      restore?.()
      this.push({ role: "assistant", kind: "error", text: errorText(err) })
      throw err
    } finally {
      this.setBusy(false)
      this.drainSoon()
    }
  }

  /** Check queued utterances one at a time; pauses while a visible reply runs. */
  private async drain(): Promise<void> {
    if (this.draining) return
    this.draining = true
    try {
      while (this.queued && !this.busy) {
        // A half-sentence left unanswered just before is checked together with what followed it.
        const held = this.heldFragment()
        this.parts = held ? (this.fragment?.parts ?? 1) + 1 : 1
        const next: string = held ? `${held} ${this.queued}`.slice(-FRAGMENT_MAX_CHARS) : this.queued
        this.queued = null
        this.fragment = null
        const mode = this.deps.settings.get().autoAnswer
        if (mode === "off" || this.deps.canAutoAnswer?.() === false) break
        // Its answer arrived while it waited in the queue; or it is a short leftover with no half-sentence to complete.
        if (this.justAnswered(next) || (!held && letterCount(next) < AUTO_ANSWER_MIN_LETTERS)) continue
        await this.answerUtterance(next, mode === "questions")
      }
    } finally {
      this.draining = false
    }
  }

  private drainSoon(): void {
    if (this.queued) void this.drain()
  }

  /** A user action wins over an undecided auto-answer check: its result is discarded. */
  private supersedeProbe(): void {
    // Cancelled, not just ignored: left running it would use tokens (and count as an answer) for a reply nobody sees.
    if (this.probe) {
      this.probe.superseded = true
      this.probe.abort.abort()
    }
    this.probe = null
  }

  private async answerUtterance(text: string, mayDecline: boolean): Promise<void> {
    const answer = "answer it directly: give the answer itself, ready to say out loud, never advice about how to answer"
    // One spoken question often arrives as several utterances (a pause inside it), followed by words that ask nothing
    // ("take your time", "go on"). Each used to get its own answer: 2-3 answers to one question (2026-12-04).
    // About a third of real utterances end without punctuation (measured 2026-12-04): some are cut mid-sentence by a
    // pause, most are complete. A missed question is worse than a repeated answer, so the hint leans towards answering.
    const unfinished = SENTENCE_END.test(text)
      ? ""
      : ` It has no punctuation at the end, so the sentence may or may not be finished: if it already reads as a complete question or request, answer it; reply ${SKIP_TOKEN} only if it clearly breaks off mid-sentence or asks nothing.`
    const ask = mayDecline
      ? `Heard in the meeting: "${text}"\n\nDecide whether the user now owes a reply that has not been given yet. If any part of this is a question, a request or a task for the user (in any language) that has not been answered above, ${answer}; filler or waiting words around it change nothing. When it finishes a question that began just before it in the transcript, answer that whole question. Otherwise reply with exactly ${SKIP_TOKEN} and nothing else: small talk or a plain statement; a sentence that clearly breaks off unfinished, because the rest is still being said; or words that only go with something you already answered above and ask nothing new (waiting, encouraging, acknowledging, an afterthought).${unfinished}`
      : `Heard in the meeting: "${text}"\n\nThe user wants an answer to this: ${answer}.`
    this.checkingUnfinished = mayDecline && unfinished !== ""
    let message: ChatMessage | null
    try {
      message = await this.reply(ask, "auto", { heard: text, gate: mayDecline })
    } finally {
      this.checkingUnfinished = false
    }
    // Left unanswered and unfinished: held, to be checked again together with whatever is heard next.
    // Not for ever: after a few joins the next utterance starts fresh (about a third of real utterances end unpunctuated).
    // Only when the AI itself left it unanswered: a check the user overrode (Answer now, a typed question) or one that
    // failed holds nothing, or the next utterance would be joined with words the user just had answered.
    this.fragment = mayDecline && this.modelSkipped && unfinished !== "" && this.parts < FRAGMENT_MAX_PARTS ? { text, at: Date.now(), parts: this.parts } : null
    if (message) {
      this.answered = { words: wordsOf(text), at: Date.now() }
      this.emit("auto-answer", message)
    }
  }

  /**
   * One LLM turn. For an auto-answer, `heard` is pushed to the conversation only once the
   * reply commits to answering; with `gate`, the start of the stream is held back until it
   * is clear whether the model answered or returned SKIP_TOKEN, so a skip shows nothing at all.
   */
  private async reply(userContent: string, kind: "text" | "auto", opts: { heard?: string; gate?: boolean } = {}): Promise<ChatMessage | null> {
    // send() has already pushed the user's message; an auto-answer has not pushed anything yet.
    const history = opts.heard === undefined ? this.history.slice(0, -1) : this.history
    const messages = buildMessages({ system: this.systemPrompt(), history, transcript: this.deps.session.transcriptText() })
    messages.push({ role: "user", content: userContent })

    const id = newId()
    this.modelSkipped = false
    const probe = opts.gate ? { superseded: false, abort: new AbortController() } : null
    if (probe) this.probe = probe
    let state: "wait" | "skip" | "answer" = probe ? "wait" : "answer"
    let committed = false
    let head = ""
    /** Become visible: show what was heard and mark chat busy. Refused if a user action took over. */
    const commit = (): boolean => {
      if (probe) {
        if (probe.superseded || this.busy) return false
        this.probe = null
      }
      if (opts.heard !== undefined) this.push({ role: "user", kind: "auto", text: opts.heard })
      this.setBusy(true)
      committed = true
      return true
    }
    if (!probe) commit()
    try {
      const { text: reply } = await this.deps.llm.chat(messages, (delta) => {
        if (state === "skip") return
        if (state === "wait") {
          head += delta
          const decision = gateDecision(head)
          if (decision === "wait") return
          state = decision === "answer" && commit() ? "answer" : "skip"
          if (state === "answer") this.emit("chunk", { id, text: head })
          return
        }
        this.emit("chunk", { id, text: delta })
      }, probe ? "auto" : "answer", probe?.abort.signal)
      // `state` is changed inside the stream callback, which TypeScript's narrowing cannot see.
      const outcome = state as "wait" | "skip" | "answer"
      if (outcome !== "answer") {
        if (outcome === "skip" || gateDecision(reply ?? "") !== "answer" || !commit()) {
          if (!probe?.superseded) {
            console.info("[auto-answer] no answer needed:", (opts.heard ?? "").slice(0, 120))
            this.modelSkipped = true
          }
          this.probeFailures = 0
          return null
        }
      }
      if (probe) this.probeFailures = 0
      return this.push({ id, role: "assistant", kind, text: reply || t("(empty reply)") })
    } catch (err) {
      if (committed) this.push({ id, role: "assistant", kind: "error", text: errorText(err) })
      else {
        console.warn("[auto-answer] failed:", errorText(err))
        if (!probe?.superseded) this.noteProbeFailure(err)
      }
      return null
    } finally {
      if (probe && this.probe === probe) this.probe = null
      if (committed) this.setBusy(false)
    }
  }

  /**
   * A hands-free check failed. Nothing is on screen for a check, so auto-answer just looked dead when a limit was
   * reached or the server was down. The user is told why: at once for a limit or a sign-in problem (it won't pass by
   * itself), after three failures in a row for server or network trouble, never for "busy" / "slow down" (the next
   * utterance is checked anyway). Each reason once, and again only if it is still failing minutes later.
   */
  private noteProbeFailure(err: unknown): void {
    const code = (err as { error?: { code?: string } })?.error?.code ?? ""
    if (code === "busy" || code === "rate_limit") return
    this.probeFailures++
    if (!PROBE_STOP_CODES.has(code) && this.probeFailures < PROBE_FAILURES_BEFORE_NOTICE) return
    const reason = errorText(err)
    const told = this.probeFailure
    if (told && told.text === reason && Date.now() - told.at < PROBE_FAILURE_REPEAT_MS) return
    this.probeFailure = { text: reason, at: Date.now() }
    // The listening limit's own message already says auto-answer is paused.
    this.push({ role: "assistant", kind: "error", text: code === "listening_limit" ? reason : `${t("Auto-answer is paused.")} ${reason}` })
  }

  /** A new session, or the chat was cleared: nothing heard before counts any more. */
  resetHeard(): void {
    this.queued = null
    this.fragment = null
    this.answered = null
    this.probeFailure = null
    this.probeFailures = 0
  }

  private systemPrompt(): string {
    return composeSystemPrompt(this.deps.settings.activePrompt(), this.deps.settings.get(), this.deps.llm.languageInstruction())
  }

  private push(partial: Omit<ChatMessage, "id" | "timestamp"> & { id?: string }): ChatMessage {
    const message: ChatMessage = { id: partial.id ?? newId(), timestamp: Date.now(), ...partial }
    this.history.push(message)
    if (this.history.length > MAX_HISTORY) this.history = this.history.slice(-MAX_HISTORY)
    this.emit("message", message)
    return message
  }

  private setBusy(value: boolean): void {
    this.busy = value
    this.emit("busy", value)
  }
}

export interface PromptParts {
  system: string
  history: ChatMessage[]
  transcript: string
}

/** The active prompt plus the user's background notes, the answer layout and length, and the language. */
export function composeSystemPrompt(prompt: Prompt, settings: Pick<Settings, "answerLength"> & { spokenVariant?: boolean }, languageInstruction: string): string {
  const parts = [prompt.content.trim()]
  const notes = prompt.notes?.trim()
  if (notes) parts.push(`Background about the user, use it whenever relevant:\n${notes}`)
  parts.push(ANSWER_FORMAT)
  parts.push(ANSWER_LENGTHS[settings.answerLength]?.instruction ?? ANSWER_LENGTHS.auto.instruction)
  if (settings.spokenVariant) parts.push(
    "Give two versions of each answer in one response. First, use the normal answer format above. " +
    "After it, write the exact marker [[SPOKEN]] on its own line, then a short natural spoken paragraph " +
    "that answers the same question directly, without bullets, Markdown, preambles, or coaching. " +
    "Use only facts in the question or context; never invent personal experience. " +
    "The spoken paragraph is an additional version, even when the normal answer is short. " +
    "If the only correct response is [no-answer], output that token alone."
  )
  parts.push(languageInstruction)
  return parts.join("\n\n")
}

/** Assemble the LLM message list: system prompt, live-meeting context, recent history. */
export function buildMessages(parts: PromptParts): LlmMessage[] {
  const messages: LlmMessage[] = [{ role: "system", content: parts.system }]

  const transcript = parts.transcript.trim()
  if (transcript) {
    messages.push({
      role: "system",
      content:
        "Live transcript of the meeting the user is in right now (most recent last). Use it as context when relevant:\n" +
        transcript.slice(-TRANSCRIPT_IN_PROMPT)
    })
  }

  for (const m of parts.history.slice(-HISTORY_IN_PROMPT)) {
    if (m.kind === "error") continue
    let content = m.text
    if (m.kind === "screenshot") content = `[Screenshot analysis]\n${m.text}`
    if (m.kind === "auto" && m.role === "user") content = `[Heard in the meeting] ${m.text}`
    messages.push({ role: m.role, content })
  }
  return messages
}

/**
 * What the model replies, alone, when what it heard needs no answer. The model decides in
 * any language; word lists of question openers were English-only and missed most questions.
 */
export const SKIP_TOKEN = "[no-answer]"

/**
 * Gate on the start of a streamed reply: still undecided, the skip marker, or a real answer.
 * Answers open with a bold sentence, so leading markdown is ignored: "**[no-answer]**" is a skip too.
 */
export function gateDecision(soFar: string): "wait" | "skip" | "answer" {
  const t = soFar.replace(/^[\s*_`]+/, "")
  if (!t) return "wait"
  if (t.startsWith(SKIP_TOKEN)) return "skip"
  if (SKIP_TOKEN.startsWith(t)) return "wait"
  return "answer"
}

function letterCount(text: string): number {
  return (text.match(/[\p{L}\p{N}]/gu) ?? []).length
}

/** The letters and digits of a text, lower-cased: equal for the same words whatever the punctuation or spacing. */
function wordsOf(text: string): string {
  return (text.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? []).join(" ")
}

function errorText(err: unknown): string {
  return describeRelayError(err)
}

function newId(): string {
  return `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 7)}`
}

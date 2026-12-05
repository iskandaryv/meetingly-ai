import { describe, expect, it } from "vitest"
import { ChatService, SKIP_TOKEN } from "../electron/services/chat"
import { DEFAULT_PROMPT, type ChatMessage, type Utterance } from "../shared/types"

// The answering code with a fake AI: every call is recorded with what it was asked, and answers when the test says.

interface Call {
  heard: string
  task: string
  /** Aborted when the app cancelled this call. */
  signal?: AbortSignal
  messages: { role: string; content: string }[]
  finish: (reply: string) => void
  fail: (err: unknown) => void
}

function setup(over: { autoAnswer?: "off" | "questions" | "always"; last?: Utterance | null } = {}) {
  const calls: Call[] = []
  const state = { last: over.last ?? null as Utterance | null }
  const llm = {
    languageInstruction: () => "Respond in English.",
    chat: (messages: { role: string; content: string }[], onChunk: ((d: string) => void) | undefined, task: string, signal?: AbortSignal) =>
      new Promise<{ text: string; tokens: number }>((resolve, reject) => {
        const ask = messages[messages.length - 1].content
        calls.push({
          heard: /Heard in the meeting: "([\s\S]*?)"\n/.exec(ask)?.[1] ?? ask,
          task,
          signal,
          messages,
          finish: (reply) => {
            onChunk?.(reply)
            resolve({ text: reply, tokens: 1 })
          },
          fail: reject
        })
      })
  }
  const chat = new ChatService({
    settings: { get: () => ({ autoAnswer: over.autoAnswer ?? "questions", answerLength: "auto" }), activePrompt: () => DEFAULT_PROMPT } as never,
    llm: llm as never,
    session: { transcriptText: () => "", getLastUtterance: () => state.last } as never,
    capture: async () => ({ base64: "", width: 1, height: 1 }) as never
  })
  const shown: ChatMessage[] = []
  chat.on("message", (m: ChatMessage) => shown.push(m))
  const them = (text: string): Utterance => {
    const u: Utterance = { text, speaker: null, channel: "them", timestamp: Date.now() }
    state.last = u
    return u
  }
  const answers = () => shown.filter((m) => m.role === "assistant" && m.kind !== "error")
  return { chat, calls, shown, them, answers, state }
}

const tick = () => new Promise((r) => setTimeout(r, 0))

describe("auto-answer: how many answers one question gets", () => {
  it("a question the speaker pauses inside: the half left unanswered is checked again as one with its rest", async () => {
    const { chat, calls, them } = setup()
    void chat.autoAnswer(them("So how would you design,"))
    await tick()
    expect(calls).toHaveLength(1)
    // The first half is still being checked when the rest arrives: the rest waits.
    void chat.autoAnswer(them("a rate limiter for a public API?"))
    await tick()
    expect(calls).toHaveLength(1)
    calls[0].finish(SKIP_TOKEN)
    await tick()
    expect(calls).toHaveLength(2)
    expect(calls[1].heard).toBe("So how would you design, a rate limiter for a public API?")
  })

  it("three sentences said one after another are joined while the first is being answered", async () => {
    const { chat, calls, them, answers } = setup()
    void chat.autoAnswer(them("Tell me about yourself."))
    await tick()
    void chat.autoAnswer(them("What did you build at Acme?"))
    void chat.autoAnswer(them("And why did you leave?"))
    await tick()
    calls[0].finish("**I am a backend engineer.**")
    await tick()
    expect(calls).toHaveLength(2)
    expect(calls[1].heard).toBe("What did you build at Acme? And why did you leave?")
    calls[1].finish("**I built the billing service.**")
    await tick()
    expect(answers()).toHaveLength(2)
  })

  it("Answer now during a check answers once; the checked utterance is not answered again afterwards", async () => {
    const { chat, calls, them, answers } = setup()
    void chat.autoAnswer(them("What is Kafka?"))
    await tick()
    expect(calls).toHaveLength(1) // the invisible check
    const pressed = chat.answerLast()
    await tick()
    expect(calls).toHaveLength(2) // the visible answer the user asked for
    calls[0].finish("**Kafka is a log.**") // the check would have answered too: it must stay invisible
    calls[1].finish("**Kafka is a distributed log.**")
    await pressed
    await tick()
    expect(answers()).toHaveLength(1)
    expect(calls).toHaveLength(2)
  })

  it("an utterance that arrives while an answer is on screen, then Answer now for it: one answer, not two", async () => {
    const { chat, calls, them, answers } = setup()
    void chat.send("explain kafka")
    await tick()
    void chat.autoAnswer(them("How do consumer groups rebalance?")) // waits: an answer is running
    await tick()
    expect(calls).toHaveLength(1)
    calls[0].finish("**Kafka is a log.**")
    await tick()
    // The waiting utterance is now being checked. The user presses Answer for that same utterance.
    expect(calls).toHaveLength(2)
    const pressed = chat.answerLast()
    await tick()
    calls[1].finish("**They rebalance on membership change.**")
    calls[2]?.finish("**Groups rebalance when members join or leave.**")
    await pressed
    await tick()
    expect(answers().filter((m) => m.kind === "auto")).toHaveLength(1)
  })

  it("Answer now pressed twice for the same utterance answers it twice", async () => {
    const { chat, calls, them, answers } = setup({ autoAnswer: "off" })
    them("What is Kafka?")
    const first = chat.answerLast()
    await tick()
    calls[0].finish("**Kafka is a log.**")
    await first
    const second = chat.answerLast()
    await tick()
    expect(calls).toHaveLength(2)
    calls[1].finish("**Kafka is a log.**")
    await second
    expect(answers()).toHaveLength(2)
  })

  it("Answer now for an utterance auto-answer already answered answers it again", async () => {
    const { chat, calls, them, answers } = setup()
    void chat.autoAnswer(them("What is Kafka?"))
    await tick()
    calls[0].finish("**Kafka is a log.**")
    await tick()
    expect(answers()).toHaveLength(1)
    const pressed = chat.answerLast()
    await tick()
    expect(calls).toHaveLength(2)
    calls[1].finish("**Kafka is a distributed log.**")
    await pressed
    expect(answers()).toHaveLength(2)
  })

  it("Answer now while the utterance waits in the queue: it is answered, then checked again from the queue", async () => {
    const { chat, calls, them, answers } = setup()
    void chat.send("explain kafka")
    await tick()
    void chat.autoAnswer(them("How do consumer groups rebalance?")) // queued behind the visible answer
    await tick()
    calls[0].finish("**Kafka is a log.**")
    await tick()
    expect(calls).toHaveLength(2) // the queued utterance's check has started
    calls[1].finish(SKIP_TOKEN)
    await tick()
    // New utterance arrives while the user's own question is being answered, and the user presses Answer after.
    void chat.send("and partitions?")
    await tick()
    void chat.autoAnswer(them("What about exactly-once delivery?"))
    await tick()
    calls[2].finish("**Partitions split a topic.**")
    await tick()
    const before = calls.length
    const pressed = chat.answerLast()
    await tick()
    for (const c of calls.slice(before - 1)) c.finish("**Use idempotent producers and transactions.**")
    await pressed
    await tick()
    const exactlyOnce = answers().filter((m) => m.kind === "auto")
    expect(exactlyOnce.length).toBe(1)
  })

  it("Answer now for an utterance still waiting behind a check: answered once, not checked again afterwards", async () => {
    const { chat, calls, them, answers } = setup()
    void chat.autoAnswer(them("Let me think about the next one."))
    await tick()
    expect(calls).toHaveLength(1) // being checked
    void chat.autoAnswer(them("How do consumer groups rebalance?")) // waits behind the check
    await tick()
    const pressed = chat.answerLast() // the user wants that one answered now
    await tick()
    expect(calls).toHaveLength(2)
    calls[0].finish(SKIP_TOKEN)
    calls[1].finish("**They rebalance when members join or leave.**")
    await pressed
    await tick()
    expect(answers()).toHaveLength(1)
    // The utterance the user just had answered must not go to the AI a second time.
    expect(calls).toHaveLength(2)
  })

  it("the same words heard again right after their answer are not sent to the AI a second time", async () => {
    const { chat, calls, them, answers } = setup()
    void chat.autoAnswer(them("Why should we hire you?"))
    await tick()
    calls[0].finish("**Because I ship.**")
    await tick()
    void chat.autoAnswer(them("why should we hire you"))
    await tick()
    expect(calls).toHaveLength(1)
    expect(answers()).toHaveLength(1)
    // Different words are a new question.
    void chat.autoAnswer(them("Why should we promote you?"))
    await tick()
    expect(calls).toHaveLength(2)
  })

  it("tells the AI when the speaker stopped mid-sentence, and only then", async () => {
    const { chat, calls, them } = setup()
    void chat.autoAnswer(them("So how would you design,"))
    await tick()
    expect(calls[0].messages.at(-1)!.content).toContain("no punctuation at the end")
    calls[0].finish(SKIP_TOKEN)
    await tick()
    void chat.autoAnswer(them("a rate limiter for a public API?"))
    await tick()
    // The half-sentence that got no answer is checked again together with its rest, as one question.
    expect(calls[1].heard).toBe("So how would you design, a rate limiter for a public API?")
    expect(calls[1].messages.at(-1)!.content).not.toContain("no punctuation at the end")
  })

  it("a half-sentence is not carried into an utterance that comes much later, or after it was answered", async () => {
    const { chat, calls, them } = setup()
    void chat.autoAnswer(them("So how would you design,"))
    await tick()
    calls[0].finish("**I would start with the requirements.**") // the AI answered it after all: nothing is held
    await tick()
    void chat.autoAnswer(them("What is Kafka?"))
    await tick()
    expect(calls[1].heard).toBe("What is Kafka?")
    calls[1].finish(SKIP_TOKEN)
    await tick()
    // A complete sentence that needed no answer is not held either.
    void chat.autoAnswer(them("And what about Redis?"))
    await tick()
    expect(calls[2].heard).toBe("And what about Redis?")
  })

  it("a short rest of a sentence left unanswered as unfinished is checked with it", async () => {
    const { chat, calls, them } = setup()
    void chat.autoAnswer(them("UDP")) // on its own: too short to be worth a check
    await tick()
    expect(calls).toHaveLength(0)
    void chat.autoAnswer(them("explain the difference between TCP and"))
    await tick()
    calls[0].finish(SKIP_TOKEN)
    await tick()
    void chat.autoAnswer(them("UDP"))
    await tick()
    expect(calls).toHaveLength(2)
    expect(calls[1].heard).toBe("explain the difference between TCP and UDP")
  })

  it("a failing check tells the user once why hands-free answers stopped, not on every utterance", async () => {
    const { chat, calls, them, shown } = setup()
    const limit = Object.assign(new Error("429"), { status: 429, error: { code: "daily_limit", message: "Today's usage limit is reached. It resets at midnight UTC.", plan: "pro" } })
    for (const text of ["What is Kafka?", "And what is a partition?", "How do offsets work?"]) {
      void chat.autoAnswer(them(text))
      await tick()
      calls.at(-1)!.fail(limit)
      await tick()
    }
    const errors = shown.filter((m) => m.kind === "error")
    expect(errors).toHaveLength(1)
    expect(errors[0].text).toContain("Auto-answer is paused.")
    expect(errors[0].text).toContain("usage limit")
  })

  it("server or network trouble is said only after three checks failed in a row; a check that works resets the count", async () => {
    const { chat, calls, them, shown } = setup()
    const down = () => Object.assign(new Error("503"), { status: 503 })
    const errors = () => shown.filter((m) => m.kind === "error")
    const hear = async (text: string, outcome: "fail" | "skip") => {
      void chat.autoAnswer(them(text))
      await tick()
      if (outcome === "fail") calls.at(-1)!.fail(down())
      else calls.at(-1)!.finish(SKIP_TOKEN)
      await tick()
    }
    await hear("What is Kafka?", "fail")
    await hear("And what is a partition?", "fail")
    expect(errors()).toHaveLength(0) // a blip: the next utterance is checked anyway
    await hear("Nice weather today.", "skip")
    await hear("How do offsets work?", "fail")
    await hear("What is a consumer group?", "fail")
    expect(errors()).toHaveLength(0)
    await hear("And what is a broker?", "fail")
    expect(errors()).toHaveLength(1)
    expect(errors()[0].text).toContain("Auto-answer is paused.")
  })

  it("never reports 'busy' or 'slow down', and doesn't say 'paused' twice for the listening limit", async () => {
    const { chat, calls, them, shown } = setup()
    const refuse = (code: string, message: string) => Object.assign(new Error("429"), { status: 429, error: { code, message, plan: "free", hours: 0.5 } })
    for (const code of ["busy", "rate_limit", "busy", "rate_limit"]) {
      void chat.autoAnswer(them(`Question about ${code} number ${calls.length}?`))
      await tick()
      calls.at(-1)!.fail(refuse(code, "x"))
      await tick()
    }
    expect(shown.filter((m) => m.kind === "error")).toHaveLength(0)
    void chat.autoAnswer(them("What is Kafka?"))
    await tick()
    calls.at(-1)!.fail(refuse("listening_limit", "Live suggestions and auto-answer are paused: today's 0.5 hours are used up."))
    await tick()
    const errors = shown.filter((m) => m.kind === "error")
    expect(errors).toHaveLength(1)
    expect(errors[0].text.match(/paused/g)).toHaveLength(1)
  })

  it("the short rest of a half-sentence that arrives while the half is still being checked is not lost", async () => {
    const { chat, calls, them } = setup()
    void chat.autoAnswer(them("explain the difference between TCP and"))
    await tick()
    void chat.autoAnswer(them("UDP")) // arrives before the check of the first half is back
    await tick()
    expect(calls).toHaveLength(1)
    calls[0].finish(SKIP_TOKEN)
    await tick()
    expect(calls).toHaveLength(2)
    expect(calls[1].heard).toBe("explain the difference between TCP and UDP")
  })

  it("a short utterance heard during a check that then answers is dropped, not sent on its own", async () => {
    const { chat, calls, them, answers } = setup()
    void chat.autoAnswer(them("so what is Kafka"))
    await tick()
    void chat.autoAnswer(them("Hm."))
    await tick()
    calls[0].finish("**Kafka is a log.**")
    await tick()
    expect(calls).toHaveLength(1)
    expect(answers()).toHaveLength(1)
  })

  it("clearing the chat forgets what was just answered: the same question can be asked again", async () => {
    const { chat, calls, them } = setup()
    void chat.autoAnswer(them("What is Kafka?"))
    await tick()
    calls[0].finish("**Kafka is a log.**")
    await tick()
    chat.clear()
    void chat.autoAnswer(them("What is Kafka?"))
    await tick()
    expect(calls).toHaveLength(2)
  })

  it("a half-sentence the user had answered with Answer now is not glued onto the next utterance", async () => {
    const { chat, calls, them } = setup()
    void chat.autoAnswer(them("so how would you design a rate limiter"))
    await tick()
    const pressed = chat.answerLast() // overrides the check of that unpunctuated utterance
    await tick()
    calls[0].fail(new Error("Request was aborted."))
    calls[1].finish("**A token bucket in Redis.**")
    await pressed
    await tick()
    void chat.autoAnswer(them("What is Kafka?"))
    await tick()
    expect(calls.at(-1)!.heard).toBe("What is Kafka?")
  })

  it("a cancelled check that ends quietly with half a reply (what the SDK does mid-stream) shows nothing and holds nothing", async () => {
    const { chat, calls, them } = setup()
    void chat.autoAnswer(them("so how would you design a rate limiter"))
    await tick()
    const pressed = chat.answerLast()
    await tick()
    calls[0].finish("[no-") // the stream of the cancelled check just stops
    calls[1].finish("**A token bucket in Redis.**")
    await pressed
    await tick()
    expect(chat.getHistory().filter((m) => m.role === "assistant").map((m) => m.text)).toEqual(["**A token bucket in Redis.**"])
    void chat.autoAnswer(them("What is Kafka?"))
    await tick()
    expect(calls.at(-1)!.heard).toBe("What is Kafka?")
  })

  it("a half-sentence whose check failed is not held either", async () => {
    const { chat, calls, them } = setup()
    void chat.autoAnswer(them("so how would you design"))
    await tick()
    calls[0].fail(Object.assign(new Error("503"), { status: 503 }))
    await tick()
    void chat.autoAnswer(them("What is Kafka?"))
    await tick()
    expect(calls.at(-1)!.heard).toBe("What is Kafka?")
  })

  it("a check the user overrides with Answer now is cancelled, not left running", async () => {
    const { chat, calls, them, answers, shown } = setup()
    void chat.autoAnswer(them("What is Kafka?"))
    await tick()
    expect(calls[0].signal?.aborted).toBe(false)
    const pressed = chat.answerLast()
    await tick()
    expect(calls[0].signal?.aborted).toBe(true)
    expect(calls[1].signal).toBeUndefined() // the visible answer is not cancelled this way
    calls[0].fail(new Error("Request was aborted."))
    calls[1].finish("**Kafka is a log.**")
    await pressed
    await tick()
    expect(answers()).toHaveLength(1)
    expect(shown.filter((m) => m.kind === "error")).toHaveLength(0) // a cancelled check is not a failure
  })

  it("always mode answers every utterance, fragments included", async () => {
    const { chat, calls, them, answers } = setup({ autoAnswer: "always" })
    void chat.autoAnswer(them("Okay, so."))
    await tick()
    calls[0].finish("**Sure.**")
    await tick()
    void chat.autoAnswer(them("Let's talk about Kafka."))
    await tick()
    calls[1].finish("**Kafka is a log.**")
    await tick()
    expect(answers()).toHaveLength(2)
  })
})

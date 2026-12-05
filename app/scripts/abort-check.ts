// Cancels a streamed completion the way a superseded auto-answer check does (llm.ts passes the same `signal`),
// against the real upstream: the stream must stop with the SDK's abort error, well before the full answer.
// Env: UPSTREAM_BASE_URL, UPSTREAM_API_KEY, SIM_MODEL.
import OpenAI from "openai"

async function main() {
  const client = new OpenAI({ baseURL: process.env.UPSTREAM_BASE_URL!, apiKey: process.env.UPSTREAM_API_KEY! })
  const abort = new AbortController()
  const started = Date.now()
  let chunks = 0
  try {
    const stream = await client.chat.completions.create(
      { model: process.env.SIM_MODEL || "gpt-5.6-luna", stream: true, messages: [{ role: "user", content: "Write 600 words about the history of railways." }] },
      { signal: abort.signal }
    )
    for await (const part of stream) {
      if (part.choices[0]?.delta?.content) chunks++
      if (chunks === 3) abort.abort()
    }
    // The SDK ends a cancelled stream quietly (no error once the reply has started), so the count tells: a full
    // 600-word answer is hundreds of chunks.
    if (chunks <= 5) console.log(`cancelled quietly after ${chunks} chunks, ${Date.now() - started} ms`)
    else {
      console.log(`NOT CANCELLED: the stream ran on, ${chunks} chunks, ${Date.now() - started} ms`)
      process.exit(1)
    }
  } catch (err) {
    const e = err as Error
    console.log(`cancelled after ${chunks} chunks, ${Date.now() - started} ms: ${e.constructor.name}: ${e.message}`)
  }
}

void main()

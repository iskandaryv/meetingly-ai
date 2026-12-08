//! The auto-answer simulator (scripts/autoanswer-sim.ts) for the Rust chat code: scripted "them" utterances with
//! real pauses through the Rust ChatService and the real model, counting answers per scenario. Dev tool only.
//!   meetingly.exe --chat-sim <scenarios.json> [runs] [gapMs] [set: all|quality]
//! Env: UPSTREAM_BASE_URL, UPSTREAM_API_KEY, SIM_MODEL (default gpt-5.6-luna), SIM_MS_PER_CHAR (55), SIM_PARALLEL (6).

use crate::chat::{Capture, ChatDeps, ChatService, ChatSettings, SessionView, Utterance};
use crate::llm::{Chat, LlmError, LlmResult, Message, OnChunk, Task};
use crate::meetings::now_ms;
use crate::settings::Prompt;
use crate::shared::SHARED;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

struct Upstream {
    http: reqwest::Client,
    base: String,
    key: String,
    model: String,
    language: String,
    calls: AtomicU64,
    tokens: AtomicU64,
}

#[async_trait::async_trait]
impl Chat for Upstream {
    /// One streamed completion through the gateway, the way the relay sends it (reasoning low, usage on).
    async fn chat(&self, messages: Vec<Message>, mut on_chunk: Option<OnChunk>, _task: Task, cancel: Option<CancellationToken>) -> Result<LlmResult, LlmError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let body = json!({ "model": self.model, "messages": messages, "stream": true, "max_completion_tokens": 2048, "reasoning_effort": "low", "stream_options": { "include_usage": true } });
        let res = self.http.post(format!("{}/chat/completions", self.base)).bearer_auth(&self.key).header("User-Agent", "Mozilla/5.0").json(&body).send().await.map_err(|e| LlmError { network: true, message: e.to_string(), ..Default::default() })?;
        if !res.status().is_success() {
            return Err(LlmError { status: Some(res.status().as_u16()), message: res.text().await.unwrap_or_default().chars().take(200).collect(), ..Default::default() });
        }
        let mut stream = res.bytes_stream();
        let (mut buf, mut out) = (String::new(), LlmResult::default());
        loop {
            let next = match &cancel {
                Some(c) => tokio::select! { _ = c.cancelled() => return Err(LlmError { aborted: true, message: "aborted".into(), ..Default::default() }), n = stream.next() => n },
                None => stream.next().await,
            };
            let Some(Ok(chunk)) = next else { break };
            buf.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(end) = buf.find('\n') {
                let line = buf[..end].trim().to_string();
                buf.drain(..=end);
                let Some(data) = line.strip_prefix("data:") else { continue };
                let Ok(v) = serde_json::from_str::<Value>(data.trim()) else { continue };
                let delta = v["choices"][0]["delta"]["content"].as_str().unwrap_or("").to_string();
                if !delta.is_empty() {
                    out.text.push_str(&delta);
                    if let Some(f) = on_chunk.as_mut() {
                        f(&delta);
                    }
                }
                if let Some(t) = v["usage"]["total_tokens"].as_u64() {
                    out.tokens = t;
                }
            }
        }
        self.tokens.fetch_add(out.tokens, Ordering::SeqCst);
        Ok(out)
    }
    async fn vision(&self, _b: &str, _p: &str, _s: Option<&str>) -> Result<LlmResult, LlmError> {
        Err(LlmError::message("not in the simulator"))
    }
    fn language_instruction(&self, _code: Option<&str>) -> String {
        crate::shared::language(&self.language).instruction.clone()
    }
}

struct Settings(Prompt);
impl ChatSettings for Settings {
    fn auto_answer(&self) -> String {
        "questions".into()
    }
    fn answer_length(&self) -> String {
        "auto".into()
    }
    fn active_prompt(&self) -> Prompt {
        self.0.clone()
    }
}

#[derive(Default)]
struct Session {
    lines: Mutex<Vec<String>>,
    last: Mutex<Option<Utterance>>,
}
impl SessionView for Session {
    fn transcript_text(&self) -> String {
        let l = self.lines.lock().unwrap();
        if l.is_empty() {
            String::new()
        } else {
            format!("Them: {}", l.join(" "))
        }
    }
    fn last_utterance(&self) -> Option<Utterance> {
        self.last.lock().unwrap().clone()
    }
}

async fn play(scenario: &Value, base: &str, key: &str, model: &str, gap_ms: u64, ms_per_char: u64) -> (usize, u64, u64, Vec<String>) {
    let lang = scenario["lang"].as_str().unwrap_or("en").to_string();
    let llm = Arc::new(Upstream { http: reqwest::Client::new(), base: base.into(), key: key.into(), model: model.into(), language: lang, calls: AtomicU64::new(0), tokens: AtomicU64::new(0) });
    let session = Arc::new(Session::default());
    let prompt: Prompt = serde_json::from_value(SHARED.default_prompt.clone()).unwrap();
    let chat = ChatService::new(ChatDeps {
        settings: Arc::new(Settings(prompt)),
        llm: llm.clone(),
        session: session.clone(),
        capture: Arc::new(|| Box::pin(async { Ok(Capture { base64: String::new(), width: 0, height: 0 }) })),
        hide_for_capture: None,
        can_auto_answer: None,
    });
    let log = Arc::new(Mutex::new(vec![]));
    let l = log.clone();
    chat.events.on("message", move |m| {
        let text: String = m["text"].as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(110).collect();
        l.lock().unwrap().push(if m["role"] == "user" { format!("   heard -> \"{text}\"") } else { format!("   ANSWER ({}): {text}", m["kind"].as_str().unwrap_or("")) });
    });
    let mut pending = vec![];
    for line in scenario["lines"].as_array().cloned().unwrap_or_default() {
        let text = line.as_str().unwrap_or("").to_string();
        session.lines.lock().unwrap().push(text.clone());
        let u = Utterance { text: text.clone(), speaker: None, channel: Some("them".into()), timestamp: now_ms() };
        *session.last.lock().unwrap() = Some(u.clone());
        pending.push(tokio::spawn(chat.clone().auto_answer(u)));
        // The pause, plus roughly the time it takes to say the next line.
        tokio::time::sleep(Duration::from_millis(gap_ms + text.chars().count() as u64 * ms_per_char)).await;
    }
    for p in pending {
        let _ = p.await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let answers = chat.history().iter().filter(|m| m.role == "assistant" && m.kind == "auto").count();
    let lines = log.lock().unwrap().clone();
    (answers, llm.calls.load(Ordering::SeqCst), llm.tokens.load(Ordering::SeqCst), lines)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let file = args.first().ok_or("scenarios.json?")?;
    let runs: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let gap: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1200);
    let set = args.get(3).cloned().unwrap_or_else(|| "all".into());
    let all: Value = serde_json::from_str(&std::fs::read_to_string(file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let scenarios = all[&set].as_array().cloned().ok_or("no such set")?;
    let base = std::env::var("UPSTREAM_BASE_URL").map_err(|_| "UPSTREAM_BASE_URL?")?.trim_end_matches('/').to_string();
    let base = if base.ends_with("/v1") { base } else { format!("{base}/v1") };
    let key = std::env::var("UPSTREAM_API_KEY").map_err(|_| "UPSTREAM_API_KEY?")?;
    let model = std::env::var("SIM_MODEL").unwrap_or_else(|_| "gpt-5.6-luna".into());
    let ms_per_char: u64 = std::env::var("SIM_MS_PER_CHAR").ok().and_then(|s| s.parse().ok()).unwrap_or(55);
    let parallel: usize = std::env::var("SIM_PARALLEL").ok().and_then(|s| s.parse().ok()).unwrap_or(6);
    let verbose = std::env::var("SIM_VERBOSE").is_ok() || set == "quality";
    println!("Rust chat, model {model}, pause {gap} ms, {ms_per_char} ms per character, {runs} run(s) each, {} scenarios", scenarios.len());
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(|e| e.to_string())?;
    rt.block_on(async move {
        let jobs: Vec<(Value, usize)> = scenarios.iter().flat_map(|s| (0..runs).map(move |r| (s.clone(), r))).collect();
        let jobs = Arc::new(Mutex::new(jobs.into_iter()));
        let totals = Arc::new(Mutex::new((0usize, 0usize, 0usize, 0usize, 0u64, 0u64))); // right, runs, missed, extra, calls, tokens
        let mut workers = vec![];
        for _ in 0..parallel {
            let (jobs, totals, base, key, model) = (jobs.clone(), totals.clone(), base.clone(), key.clone(), model.clone());
            workers.push(tokio::spawn(async move {
                loop {
                    let Some((s, r)) = jobs.lock().unwrap().next() else { break };
                    let want = s["want"].as_u64().unwrap_or(1) as usize;
                    let (answers, calls, tokens, log) = play(&s, &base, &key, &model, gap, ms_per_char).await;
                    let verdict = if answers == want { "OK  " } else if answers < want { "MISSED" } else { "EXTRA" };
                    let mut out = format!("{verdict} [{}] run {}: {} utterances -> {answers} answers (want {want})", s["name"].as_str().unwrap_or(""), r + 1, s["lines"].as_array().map_or(0, |l| l.len()));
                    if answers != want || verbose {
                        out.push('\n');
                        out.push_str(&log.join("\n"));
                    }
                    println!("{out}");
                    let mut t = totals.lock().unwrap();
                    t.1 += 1;
                    if answers == want {
                        t.0 += 1;
                    } else if answers < want {
                        t.2 += 1;
                    } else {
                        t.3 += 1;
                    }
                    t.4 += calls;
                    t.5 += tokens;
                }
            }));
        }
        for w in workers {
            let _ = w.await;
        }
        let t = totals.lock().unwrap();
        println!("\nTOTAL: {} of {} runs right; {} with a question left unanswered, {} with an extra answer; {} AI calls, {} tokens", t.0, t.1, t.2, t.3, t.4, t.5);
    });
    Ok(())
}

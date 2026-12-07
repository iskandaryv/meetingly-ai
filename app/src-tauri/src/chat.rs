//! Conversation state and answering (port of electron/services/chat.ts, the 1.3.3 behaviour). One state lock,
//! never held across an await, keeps the JavaScript semantics: everything between two awaits happens at once.
//!
//! Events: "message" (ChatMessage), "chunk" ({id,text}), "busy" (bool), "cleared", "auto-answer" (ChatMessage)

use crate::events::Events;
use crate::i18n::t;
use crate::llm::{describe_relay_error, Chat, LlmError, Message, OnChunk, Task};
use crate::meetings::now_ms;
use crate::settings::{Prompt, SettingsStore};
use crate::shared::SHARED;
use futures_util::future::BoxFuture;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use tokio_util::sync::CancellationToken;

const MAX_HISTORY: usize = 40;
const HISTORY_IN_PROMPT: usize = 12;
const TRANSCRIPT_IN_PROMPT: usize = 4000;
/// Utterances shorter than this (letters and digits) are never sent: "ok", "да", "yeah".
const AUTO_ANSWER_MIN_LETTERS: usize = 4;
/// The same words heard again within this time of their answer are not answered a second time.
const REPEAT_WINDOW_MS: f64 = 120_000.0;
/// A half-sentence waits this long for its rest; after that the next utterance is a new one.
const FRAGMENT_JOIN_MS: f64 = 20_000.0;
const FRAGMENT_MAX_PARTS: usize = 4;
const FRAGMENT_MAX_CHARS: usize = 600;
const PROBE_FAILURE_REPEAT_MS: f64 = 5.0 * 60_000.0;
/// Relay refusals that stop every check until something changes: said at once.
const PROBE_STOP_CODES: [&str; 6] = ["answers_limit", "week_answers_limit", "daily_limit", "listening_limit", "network_limit", "account_required"];
const PROBE_FAILURES_BEFORE_NOTICE: u32 = 3;
/// What the model replies, alone, when what it heard needs no answer.
pub const SKIP_TOKEN: &str = "[no-answer]";

const SCREENSHOT_PROMPT: &str = "This is the user's current screen. Describe what matters and help with it: if it shows a question or a task, answer or solve it directly; if it shows code, explain or fix it; otherwise summarize what is on screen briefly.";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ChatMessage {
    pub id: String,
    pub role: String,
    pub kind: String,
    pub text: String,
    pub timestamp: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Utterance {
    pub text: String,
    pub speaker: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    pub timestamp: f64,
}

pub struct Capture {
    pub base64: String,
    pub width: u32,
    pub height: u32,
}

/// What chat reads from the recording session.
pub trait SessionView: Send + Sync {
    fn transcript_text(&self) -> String;
    fn last_utterance(&self) -> Option<Utterance>;
}

/// What chat reads from the settings.
pub trait ChatSettings: Send + Sync {
    fn auto_answer(&self) -> String;
    fn answer_length(&self) -> String;
    fn active_prompt(&self) -> Prompt;
}

impl ChatSettings for SettingsStore {
    fn auto_answer(&self) -> String {
        self.get().auto_answer
    }
    fn answer_length(&self) -> String {
        self.get().answer_length
    }
    fn active_prompt(&self) -> Prompt {
        SettingsStore::active_prompt(self)
    }
}

pub type CaptureFn = Arc<dyn Fn() -> BoxFuture<'static, Result<Capture, String>> + Send + Sync>;
/// Hides the app's windows for a capture when they are not content-protected; returns how to restore them.
pub type HideFn = Arc<dyn Fn() -> Box<dyn FnOnce() + Send> + Send + Sync>;

pub struct ChatDeps {
    pub settings: Arc<dyn ChatSettings>,
    pub llm: Arc<dyn Chat>,
    pub session: Arc<dyn SessionView>,
    pub capture: CaptureFn,
    pub hide_for_capture: Option<HideFn>,
    /// Whether hands-free answering is available now (Pro, Unlimited or the user's own key); always, when not given.
    pub can_auto_answer: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
}

struct Probe {
    superseded: AtomicBool,
    cancel: CancellationToken,
}

struct Fragment {
    text: String,
    at: f64,
    parts: usize,
}

#[derive(Default)]
struct State {
    history: Vec<ChatMessage>,
    /// A visible reply or screen analysis is in flight.
    busy: bool,
    /// An auto-answer check still deciding whether to answer. Invisible; a user action cancels it.
    probe: Option<Arc<Probe>>,
    draining: bool,
    queued: Option<String>,
    answered: Option<(String, f64)>,
    fragment: Option<Fragment>,
    parts: usize,
    model_skipped: bool,
    probe_failure: Option<(String, f64)>,
    probe_failures: u32,
    checking_unfinished: bool,
}

pub struct ChatService {
    deps: ChatDeps,
    state: Mutex<State>,
    pub events: Events,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Gate {
    Wait,
    Skip,
    Answer,
}

/// Gate on the start of a streamed reply: still undecided, the skip marker, or a real answer.
/// Answers open with a bold sentence, so leading markdown is ignored: "**[no-answer]**" is a skip too.
pub fn gate_decision(so_far: &str) -> Gate {
    let t = so_far.trim_start_matches(|c: char| c.is_whitespace() || c == '*' || c == '_' || c == '`');
    if t.is_empty() {
        Gate::Wait
    } else if t.starts_with(SKIP_TOKEN) {
        Gate::Skip
    } else if SKIP_TOKEN.starts_with(t) {
        Gate::Wait
    } else {
        Gate::Answer
    }
}

fn letter_count(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

/// The letters and digits of a text, lower-cased: equal for the same words whatever the punctuation or spacing.
fn words_of(text: &str) -> String {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

fn sentence_end(text: &str) -> bool {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[.?!…。？！]["'»”’)\]]*$"#).unwrap());
    RE.is_match(text)
}

pub fn new_id() -> String {
    use rand::Rng;
    let ms = now_ms() as u64;
    let mut base = String::new();
    let mut n = ms;
    while n > 0 {
        base.insert(0, std::char::from_digit((n % 36) as u32, 36).unwrap());
        n /= 36;
    }
    let mut rng = rand::thread_rng();
    let tail: String = (0..5).map(|_| std::char::from_digit(rng.gen_range(0..36), 36).unwrap()).collect();
    base + &tail
}

fn tail_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        s.to_string()
    } else {
        s.chars().skip(n - max).collect()
    }
}

/// The active prompt plus the user's background notes, the answer layout and length, and the language.
pub fn compose_system_prompt(prompt: &Prompt, answer_length: &str, language_instruction: &str) -> String {
    let mut parts = vec![prompt.content.trim().to_string()];
    if let Some(notes) = prompt.notes.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        parts.push(format!("Background about the user, use it whenever relevant:\n{notes}"));
    }
    parts.push(SHARED.answer_format.clone());
    let length = SHARED.answer_lengths.get(answer_length).or_else(|| SHARED.answer_lengths.get("auto")).map(|l| l.instruction.clone()).unwrap_or_default();
    parts.push(length);
    parts.push(language_instruction.to_string());
    parts.join("\n\n")
}

/// The LLM message list: system prompt, live-meeting context, recent history.
pub fn build_messages(system: &str, history: &[ChatMessage], transcript: &str) -> Vec<Message> {
    let mut messages = vec![Message::new("system", system)];
    let transcript = transcript.trim();
    if !transcript.is_empty() {
        messages.push(Message::new(
            "system",
            format!("Live transcript of the meeting the user is in right now (most recent last). Use it as context when relevant:\n{}", tail_chars(transcript, TRANSCRIPT_IN_PROMPT)),
        ));
    }
    let start = history.len().saturating_sub(HISTORY_IN_PROMPT);
    for m in &history[start..] {
        if m.kind == "error" {
            continue;
        }
        let content = match (m.kind.as_str(), m.role.as_str()) {
            ("screenshot", _) => format!("[Screenshot analysis]\n{}", m.text),
            ("auto", "user") => format!("[Heard in the meeting] {}", m.text),
            _ => m.text.clone(),
        };
        messages.push(Message::new(&m.role, content));
    }
    messages
}

fn error_text(err: &LlmError) -> String {
    describe_relay_error(err)
}

impl ChatService {
    pub fn new(deps: ChatDeps) -> Arc<ChatService> {
        Arc::new(ChatService { deps, state: Mutex::new(State { parts: 1, ..Default::default() }), events: Events::default() })
    }

    pub fn is_busy(&self) -> bool {
        self.state.lock().unwrap().busy
    }

    pub fn history(&self) -> Vec<ChatMessage> {
        self.state.lock().unwrap().history.clone()
    }

    pub fn clear(&self) {
        {
            let mut st = self.state.lock().unwrap();
            st.history.clear();
            Self::reset_heard_locked(&mut st);
        }
        self.events.emit("cleared", &Value::Null);
    }

    /// `prompt`, when given, is what the model gets while chat shows `text` (quick actions).
    pub async fn send(self: Arc<Self>, text: String, prompt: Option<String>) {
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() || self.is_busy() {
            return;
        }
        self.supersede_probe();
        self.push(None, "user", "text", trimmed.clone());
        let content = prompt.map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).unwrap_or(trimmed);
        self.clone().reply(content, "text", None, false).await;
        self.drain_soon();
    }

    /// Hands-free answering, for every finished utterance while listening. "questions": the model decides whether it
    /// calls for an answer and answers in the same call. "always" answers every utterance. The user's own speech
    /// (microphone channel) is context only.
    pub async fn auto_answer(self: Arc<Self>, utterance: Utterance) {
        if self.deps.settings.auto_answer() == "off" || !self.can_auto_answer() {
            return;
        }
        if utterance.channel.as_deref() == Some("you") {
            return;
        }
        let text = utterance.text.trim().to_string();
        {
            let mut st = self.state.lock().unwrap();
            // A very short utterance only counts as the rest of a half-sentence (held, or being checked now).
            if text.is_empty() || (letter_count(&text) < AUTO_ANSWER_MIN_LETTERS && Self::held_fragment(&st).is_none() && !st.checking_unfinished) {
                return;
            }
            if Self::just_answered(&st, &text) {
                return;
            }
            st.queued = Some(match st.queued.take() {
                Some(q) => format!("{q} {text}"),
                None => text,
            });
        }
        self.drain().await;
    }

    fn can_auto_answer(&self) -> bool {
        self.deps.can_auto_answer.as_ref().map_or(true, |f| f())
    }

    fn just_answered(st: &State, text: &str) -> bool {
        matches!(&st.answered, Some((words, at)) if *words == words_of(text) && now_ms() - at < REPEAT_WINDOW_MS)
    }

    fn held_fragment(st: &State) -> Option<String> {
        st.fragment.as_ref().filter(|f| now_ms() - f.at < FRAGMENT_JOIN_MS).map(|f| f.text.clone())
    }

    /// "Answer now": the last thing heard, always answered.
    pub async fn answer_last(self: Arc<Self>) -> bool {
        let Some(last) = self.deps.session.last_utterance() else { return false };
        if self.is_busy() {
            return false;
        }
        self.supersede_probe();
        {
            // What waits to be checked is this utterance or older: answering it now covers it.
            let mut st = self.state.lock().unwrap();
            st.queued = None;
            st.fragment = None;
        }
        self.clone().answer_utterance(last.text.trim().to_string(), false).await;
        self.drain_soon();
        true
    }

    pub async fn screenshot(self: Arc<Self>, prompt: Option<String>) -> Result<Value, String> {
        if self.is_busy() {
            return Err(t("Wait for the current answer to finish."));
        }
        self.supersede_probe();
        self.set_busy(true);
        let restore = self.deps.hide_for_capture.as_ref().map(|h| h());
        let result: Result<Value, String> = async {
            let shot = (self.deps.capture)().await;
            if let Some(r) = restore {
                r();
            }
            let shot = shot?;
            let p = prompt.map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).unwrap_or_else(|| SCREENSHOT_PROMPT.to_string());
            let system = self.system_prompt();
            let res = self.deps.llm.vision(&shot.base64, &p, Some(&system)).await.map_err(|e| error_text(&e))?;
            let text = if res.text.is_empty() { t("(no description)") } else { res.text.clone() };
            self.push(None, "assistant", "screenshot", text);
            Ok(json!({ "text": res.text, "tokens": res.tokens, "dimensions": format!("{}x{}", shot.width, shot.height) }))
        }
        .await;
        if let Err(e) = &result {
            self.push(None, "assistant", "error", e.clone());
        }
        self.set_busy(false);
        self.drain_soon();
        result
    }

    /// Checks queued utterances one at a time; pauses while a visible reply runs.
    async fn drain(self: Arc<Self>) {
        {
            let mut st = self.state.lock().unwrap();
            if st.draining {
                return;
            }
            st.draining = true;
        }
        loop {
            let next = {
                let mut st = self.state.lock().unwrap();
                if st.queued.is_none() || st.busy {
                    break;
                }
                // A half-sentence left unanswered just before is checked together with what followed it.
                let held = Self::held_fragment(&st);
                st.parts = if held.is_some() { st.fragment.as_ref().map_or(1, |f| f.parts) + 1 } else { 1 };
                let queued = st.queued.take().unwrap_or_default();
                let next = match &held {
                    Some(h) => tail_chars(&format!("{h} {queued}"), FRAGMENT_MAX_CHARS),
                    None => queued,
                };
                st.fragment = None;
                let mode = self.deps.settings.auto_answer();
                if mode == "off" || !self.can_auto_answer() {
                    break;
                }
                // Answered while it waited in the queue; or a short leftover with no half-sentence to complete.
                if Self::just_answered(&st, &next) || (held.is_none() && letter_count(&next) < AUTO_ANSWER_MIN_LETTERS) {
                    continue;
                }
                (next, mode == "questions")
            };
            self.clone().answer_utterance(next.0, next.1).await;
        }
        self.state.lock().unwrap().draining = false;
    }

    fn drain_soon(self: &Arc<Self>) {
        if self.state.lock().unwrap().queued.is_some() {
            tokio::spawn(self.clone().drain());
        }
    }

    /// A user action wins over an undecided auto-answer check: cancelled, so it uses no tokens nobody sees.
    fn supersede_probe(&self) {
        if let Some(p) = self.state.lock().unwrap().probe.take() {
            p.superseded.store(true, Ordering::SeqCst);
            p.cancel.cancel();
        }
    }

    async fn answer_utterance(self: Arc<Self>, text: String, may_decline: bool) {
        let answer = "answer it directly: give the answer itself, ready to say out loud, never advice about how to answer";
        // About a third of real utterances end without punctuation: some cut mid-sentence by a pause, most complete.
        // A missed question is worse than a repeated answer, so the hint leans towards answering.
        let unfinished = if sentence_end(&text) {
            String::new()
        } else {
            format!(" It has no punctuation at the end, so the sentence may or may not be finished: if it already reads as a complete question or request, answer it; reply {SKIP_TOKEN} only if it clearly breaks off mid-sentence or asks nothing.")
        };
        let ask = if may_decline {
            format!("Heard in the meeting: \"{text}\"\n\nDecide whether the user now owes a reply that has not been given yet. If any part of this is a question, a request or a task for the user (in any language) that has not been answered above, {answer}; filler or waiting words around it change nothing. When it finishes a question that began just before it in the transcript, answer that whole question. Otherwise reply with exactly {SKIP_TOKEN} and nothing else: small talk or a plain statement; a sentence that clearly breaks off unfinished, because the rest is still being said; or words that only go with something you already answered above and ask nothing new (waiting, encouraging, acknowledging, an afterthought).{unfinished}")
        } else {
            format!("Heard in the meeting: \"{text}\"\n\nThe user wants an answer to this: {answer}.")
        };
        self.state.lock().unwrap().checking_unfinished = may_decline && !unfinished.is_empty();
        let message = self.clone().reply(ask, "auto", Some(text.clone()), may_decline).await;
        let mut st = self.state.lock().unwrap();
        st.checking_unfinished = false;
        // Left unanswered and unfinished by the AI itself: held, to be checked again with whatever is heard next.
        // Not when the user overrode the check or it failed, and not for ever.
        st.fragment = if may_decline && st.model_skipped && !unfinished.is_empty() && st.parts < FRAGMENT_MAX_PARTS {
            Some(Fragment { text: text.clone(), at: now_ms(), parts: st.parts })
        } else {
            None
        };
        if let Some(m) = message {
            st.answered = Some((words_of(&text), now_ms()));
            drop(st);
            self.events.emit("auto-answer", &serde_json::to_value(&m).unwrap_or_default());
        }
    }

    /// Become visible: show what was heard and mark chat busy. Refused if a user action took over.
    fn commit(&self, probe: &Option<Arc<Probe>>, heard: &Option<String>) -> bool {
        {
            let mut st = self.state.lock().unwrap();
            if let Some(p) = probe {
                if p.superseded.load(Ordering::SeqCst) || st.busy {
                    return false;
                }
                st.probe = None;
            }
        }
        if let Some(h) = heard {
            self.push(None, "user", "auto", h.clone());
        }
        self.set_busy(true);
        true
    }

    /// One LLM turn. For an auto-answer, `heard` is shown only once the reply commits to answering; with `gate`, the
    /// start of the stream is held back until it is clear whether the model answered or skipped.
    async fn reply(self: Arc<Self>, user_content: String, kind: &str, heard: Option<String>, gate: bool) -> Option<ChatMessage> {
        let (messages, probe) = {
            let mut st = self.state.lock().unwrap();
            // send() has already shown the user's message; an auto-answer has not shown anything yet.
            let history = if heard.is_none() && !st.history.is_empty() { &st.history[..st.history.len() - 1] } else { &st.history[..] };
            let mut messages = build_messages(&self.system_prompt(), history, &self.deps.session.transcript_text());
            messages.push(Message::new("user", user_content));
            st.model_skipped = false;
            let probe = gate.then(|| Arc::new(Probe { superseded: AtomicBool::new(false), cancel: CancellationToken::new() }));
            if let Some(p) = &probe {
                st.probe = Some(p.clone());
            }
            (messages, probe)
        };
        let id = new_id();
        // Per-reply stream state: (gate, committed, head).
        let local = Arc::new(Mutex::new((if probe.is_some() { Gate::Wait } else { Gate::Answer }, false, String::new())));
        if probe.is_none() && self.commit(&probe, &heard) {
            local.lock().unwrap().1 = true;
        }
        let on_chunk: OnChunk = {
            let me = self.clone();
            let local = local.clone();
            let probe = probe.clone();
            let heard = heard.clone();
            let id = id.clone();
            Box::new(move |delta: &str| {
                let mut l = local.lock().unwrap();
                match l.0 {
                    Gate::Skip => {}
                    Gate::Wait => {
                        l.2.push_str(delta);
                        let decision = gate_decision(&l.2);
                        if decision == Gate::Wait {
                            return;
                        }
                        let committed = decision == Gate::Answer && me.commit(&probe, &heard);
                        l.0 = if committed { Gate::Answer } else { Gate::Skip };
                        if committed {
                            l.1 = true;
                            me.events.emit("chunk", &json!({ "id": id, "text": l.2 }));
                        }
                    }
                    Gate::Answer => me.events.emit("chunk", &json!({ "id": id, "text": delta })),
                }
            })
        };
        let task = if probe.is_some() { Task::Auto } else { Task::Answer };
        let result = self.deps.llm.chat(messages, Some(on_chunk), task, probe.as_ref().map(|p| p.cancel.clone())).await;
        let superseded = probe.as_ref().map_or(false, |p| p.superseded.load(Ordering::SeqCst));
        let out = match result {
            Ok(res) => {
                let outcome = local.lock().unwrap().0;
                let mut shown = true;
                if outcome != Gate::Answer {
                    let committed_now = outcome != Gate::Skip && gate_decision(&res.text) == Gate::Answer && self.commit(&probe, &heard);
                    if committed_now {
                        local.lock().unwrap().1 = true;
                    } else {
                        shown = false;
                    }
                }
                if !shown {
                    let mut st = self.state.lock().unwrap();
                    if !superseded {
                        crate::info!("auto-answer", "no answer needed: {}", heard.as_deref().unwrap_or("").chars().take(120).collect::<String>());
                        st.model_skipped = true;
                    }
                    st.probe_failures = 0;
                    None
                } else {
                    if probe.is_some() {
                        self.state.lock().unwrap().probe_failures = 0;
                    }
                    let text = if res.text.is_empty() { t("(empty reply)") } else { res.text };
                    Some(self.push(Some(id.clone()), "assistant", kind, text))
                }
            }
            Err(err) => {
                if local.lock().unwrap().1 {
                    self.push(Some(id.clone()), "assistant", "error", error_text(&err));
                } else {
                    crate::warn!("auto-answer", "failed: {}", error_text(&err));
                    if !superseded {
                        self.note_probe_failure(&err);
                    }
                }
                None
            }
        };
        {
            let mut st = self.state.lock().unwrap();
            if let (Some(p), Some(current)) = (&probe, &st.probe) {
                if Arc::ptr_eq(p, current) {
                    st.probe = None;
                }
            }
        }
        if local.lock().unwrap().1 {
            self.set_busy(false);
        }
        out
    }

    /// A hands-free check failed: at once for a limit or sign-in problem, after three in a row for server or network
    /// trouble, never for "busy" / "slow down". Each reason once, again only if it still fails minutes later.
    fn note_probe_failure(&self, err: &LlmError) {
        let code = err.code().to_string();
        if code == "busy" || code == "rate_limit" {
            return;
        }
        let reason = error_text(err);
        {
            let mut st = self.state.lock().unwrap();
            st.probe_failures += 1;
            if !PROBE_STOP_CODES.contains(&code.as_str()) && st.probe_failures < PROBE_FAILURES_BEFORE_NOTICE {
                return;
            }
            if let Some((text, at)) = &st.probe_failure {
                if *text == reason && now_ms() - at < PROBE_FAILURE_REPEAT_MS {
                    return;
                }
            }
            st.probe_failure = Some((reason.clone(), now_ms()));
        }
        // The listening limit's own message already says auto-answer is paused.
        let text = if code == "listening_limit" { reason } else { format!("{} {reason}", t("Auto-answer is paused.")) };
        self.push(None, "assistant", "error", text);
    }

    fn reset_heard_locked(st: &mut State) {
        st.queued = None;
        st.fragment = None;
        st.answered = None;
        st.probe_failure = None;
        st.probe_failures = 0;
    }

    /// A new session, or the chat was cleared: nothing heard before counts any more.
    pub fn reset_heard(&self) {
        Self::reset_heard_locked(&mut self.state.lock().unwrap());
    }

    fn system_prompt(&self) -> String {
        compose_system_prompt(&self.deps.settings.active_prompt(), &self.deps.settings.answer_length(), &self.deps.llm.language_instruction(None))
    }

    fn push(&self, id: Option<String>, role: &str, kind: &str, text: String) -> ChatMessage {
        let message = ChatMessage { id: id.unwrap_or_else(new_id), role: role.into(), kind: kind.into(), text, timestamp: now_ms() };
        {
            let mut st = self.state.lock().unwrap();
            st.history.push(message.clone());
            if st.history.len() > MAX_HISTORY {
                let cut = st.history.len() - MAX_HISTORY;
                st.history.drain(..cut);
            }
        }
        self.events.emit("message", &serde_json::to_value(&message).unwrap_or_default());
        message
    }

    fn set_busy(&self, value: bool) {
        self.state.lock().unwrap().busy = value;
        self.events.emit("busy", &json!(value));
    }
}

#[cfg(test)]
mod tests;

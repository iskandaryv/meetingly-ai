//! The suggestions rail (port of electron/services/suggestions.ts): while listening, reads the transcript every so
//! often and offers questions to ask the AI with one click, plus fixed quick actions. Never blocks chat.
//! Unlike 1.3.3, a refusal that won't pass by itself (a daily or listening limit, signed out) stops the automatic
//! runs until the session ends instead of retrying every minute (one user sent 102 refused requests in 2 hours).
//!
//! Events: "state" (SuggestionsState)

use crate::chat::ChatService;
use crate::events::Events;
use crate::i18n::t;
use crate::llm::{describe_relay_error, Chat, Message, Task};
use crate::meetings::now_ms;
use crate::settings::SettingsStore;
use crate::shared::SHARED;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_ITEMS: usize = 4;
const MAX_CHARS: usize = 140;
const TRANSCRIPT_IN_PROMPT: usize = 3000;
const MAX_CONTEXT_CHARS: usize = 500;
const RECENT_CHARS: usize = 600;
const DEBOUNCE_MS: u64 = 2000;
const MIN_INTERVAL_MS: f64 = 20_000.0;
const FIRST_RUN_CHARS: usize = 80;
const GROWTH_CHARS: usize = 120;
const BACKOFF_MS: f64 = 60_000.0;
/// Refusals that won't pass during this session: no more automatic runs until it ends.
const STOP_CODES: [&str; 5] = ["daily_limit", "listening_limit", "account_required", "network_limit", "week_answers_limit"];

const SUGGEST_PROMPT: &str = include_str!("../generated/suggest-prompt.txt");

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub id: String,
    pub text: String,
}

#[derive(Default)]
struct State {
    topic: String,
    context: String,
    items: Vec<Suggestion>,
    used: HashSet<String>,
    updating: bool,
    again: bool,
    timer: u64,
    last_run_at: f64,
    seen_chars: usize,
    failed_at: f64,
    stopped: bool,
    generation: u64,
}

pub trait TranscriptSource: Send + Sync {
    fn transcript_text(&self) -> String;
}

pub struct SuggestionService {
    settings: Arc<SettingsStore>,
    llm: Arc<dyn Chat>,
    session: Arc<dyn TranscriptSource>,
    chat: Arc<ChatService>,
    state: Mutex<State>,
    pub events: Events,
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn key(text: &str) -> String {
    squash(text).to_lowercase()
}

fn take_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Reads the model's JSON reply, tolerating code fences and prose around it. None when unreadable.
pub fn parse_suggestions(text: &str) -> Option<(String, String, Vec<String>)> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end <= start {
        return None;
    }
    let data: Value = serde_json::from_str(&text[start..=end]).ok()?;
    let list = data.get("questions")?.as_array()?;
    let mut seen = HashSet::new();
    let mut questions = vec![];
    for q in list {
        let Some(q) = q.as_str() else { continue };
        let t = squash(q);
        if t.is_empty() || !seen.insert(key(&t)) {
            continue;
        }
        questions.push(if t.chars().count() > MAX_CHARS { format!("{}…", take_chars(&t, MAX_CHARS - 1)) } else { t });
        if questions.len() == MAX_ITEMS {
            break;
        }
    }
    let topic = data["topic"].as_str().map(|s| take_chars(&squash(s), 60)).unwrap_or_default();
    let context = data["context"].as_str().map(|s| take_chars(&squash(s), MAX_CONTEXT_CHARS)).unwrap_or_default();
    Some((topic, context, questions))
}

/// New list, keeping the id of every question that was already there so the rail does not flicker.
pub fn merge_suggestions(previous: &[Suggestion], questions: Vec<String>) -> Vec<Suggestion> {
    questions
        .into_iter()
        .map(|text| {
            let id = previous.iter().find(|s| key(&s.text) == key(&text)).map(|s| s.id.clone()).unwrap_or_else(|| format!("q{}", crate::chat::new_id()));
            Suggestion { id, text }
        })
        .collect()
}

impl SuggestionService {
    pub fn new(settings: Arc<SettingsStore>, llm: Arc<dyn Chat>, session: Arc<dyn TranscriptSource>, chat: Arc<ChatService>) -> Arc<SuggestionService> {
        Arc::new(SuggestionService { settings, llm, session, chat, state: Mutex::new(State::default()), events: Events::default() })
    }

    pub fn state(&self) -> Value {
        let s = self.state.lock().unwrap();
        json!({ "topic": s.topic, "items": s.items, "updating": s.updating })
    }

    fn enabled(&self) -> bool {
        self.settings.get().suggestions
    }

    /// A finished utterance from either side.
    pub fn on_utterance(self: &Arc<Self>) {
        if !self.enabled() {
            return;
        }
        let updating = {
            let mut s = self.state.lock().unwrap();
            if s.updating {
                s.again = true;
            }
            s.updating
        };
        if !updating {
            self.schedule(DEBOUNCE_MS);
        }
    }

    /// The refresh button: ask now, whatever the interval (also after a limit stopped the automatic runs).
    pub async fn refresh(self: Arc<Self>) {
        self.state.lock().unwrap().timer += 1;
        self.run(true).await;
    }

    /// The session ended: forget everything.
    pub fn reset(&self) {
        {
            let mut s = self.state.lock().unwrap();
            s.timer += 1;
            if s.topic.is_empty() && s.items.is_empty() && !s.updating && s.seen_chars == 0 && !s.stopped {
                return;
            }
            let generation = s.generation + 1;
            *s = State { generation, timer: s.timer, ..Default::default() };
        }
        self.emit_state();
    }

    /// Ask a suggestion or a quick action; the answer streams into chat. False when chat is busy.
    pub fn use_item(self: &Arc<Self>, id: &str) -> bool {
        if self.chat.is_busy() {
            return false;
        }
        if let Some(action) = SHARED.quick_actions.iter().find(|a| a.id == id) {
            tokio::spawn(self.chat.clone().send(t(&action.label), Some(action.prompt.clone())));
            return true;
        }
        let item = {
            let mut s = self.state.lock().unwrap();
            let Some(pos) = s.items.iter().position(|x| x.id == id) else { return false };
            let item = s.items.remove(pos);
            s.used.insert(key(&item.text));
            item
        };
        self.emit_state();
        tokio::spawn(self.chat.clone().send(item.text, None));
        true
    }

    fn schedule(self: &Arc<Self>, delay_ms: u64) {
        let ticket = {
            let mut s = self.state.lock().unwrap();
            s.timer += 1;
            s.timer
        };
        let me = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            if me.state.lock().unwrap().timer == ticket {
                me.run(false).await;
            }
        });
    }

    fn run(self: Arc<Self>, force: bool) -> futures_util::future::BoxFuture<'static, ()> {
        Box::pin(async move {
            if !self.enabled() {
                return;
            }
            let transcript = self.session.transcript_text();
            let (generation, since) = {
                let mut s = self.state.lock().unwrap();
                if s.updating {
                    s.again = true;
                    return;
                }
                if transcript.trim().is_empty() {
                    return;
                }
                if !force {
                    if s.stopped {
                        return;
                    }
                    let grown = transcript.len().saturating_sub(s.seen_chars);
                    if grown < (if s.last_run_at == 0.0 { FIRST_RUN_CHARS } else { GROWTH_CHARS }) {
                        return;
                    }
                    let wait = (s.last_run_at + MIN_INTERVAL_MS).max(s.failed_at + BACKOFF_MS) - now_ms();
                    if wait > 0.0 {
                        drop(s);
                        self.schedule(wait as u64);
                        return;
                    }
                }
                let since = s.seen_chars;
                s.updating = true;
                s.again = false;
                s.last_run_at = now_ms();
                s.seen_chars = transcript.len();
                s.stopped = false;
                (s.generation, since)
            };
            self.emit_state();
            let messages = self.messages(&transcript, since);
            let result = self.llm.chat(messages, None, Task::Suggest, None).await;
            {
                let mut s = self.state.lock().unwrap();
                if s.generation != generation {
                    return;
                }
                match result {
                    Ok(res) => {
                        match parse_suggestions(&res.text) {
                            Some((topic, context, questions)) => {
                                if !topic.is_empty() {
                                    s.topic = topic;
                                }
                                if !context.is_empty() {
                                    s.context = context;
                                }
                                let fresh: Vec<String> = questions.into_iter().filter(|q| !s.used.contains(&key(q))).collect();
                                s.items = merge_suggestions(&s.items, fresh);
                            }
                            None => crate::warn!("suggestions", "unreadable reply: {}", take_chars(&res.text, 160)),
                        }
                        s.failed_at = 0.0;
                    }
                    Err(err) => {
                        s.failed_at = now_ms();
                        if STOP_CODES.contains(&err.code()) {
                            s.stopped = true;
                        }
                        crate::warn!("suggestions", "failed: {}", describe_relay_error(&err));
                    }
                }
                s.updating = false;
            }
            self.emit_state();
            let again = {
                let mut s = self.state.lock().unwrap();
                std::mem::take(&mut s.again)
            };
            if again {
                self.schedule(DEBOUNCE_MS);
            }
        })
    }

    /// `since`: transcript length at the previous run; what follows it is marked as new.
    fn messages(&self, transcript: &str, since: usize) -> Vec<Message> {
        let notes = self.settings.active_prompt().notes.unwrap_or_default();
        let mut system = vec![SUGGEST_PROMPT.trim_end().to_string()];
        if !notes.trim().is_empty() {
            system.push(format!("Background about the user:\n{}", notes.trim()));
        }
        system.push(format!("Write the topic, the context and the questions in the language this names: {}", self.llm.language_instruction(None)));

        // Character windows over the transcript (the TypeScript code counted UTF-16 units; close enough here).
        let chars: Vec<char> = transcript.chars().collect();
        let total = chars.len();
        let since_chars = transcript.get(..since.min(transcript.len())).map(|p| p.chars().count()).unwrap_or(total);
        let window_start = total.saturating_sub(TRANSCRIPT_IN_PROMPT);
        let start = if since_chars < total { since_chars } else { total.saturating_sub(RECENT_CHARS) };
        let split = start.saturating_sub(window_start).min(total - window_start);
        let window: String = chars[window_start..].iter().collect();
        let earlier: String = window.chars().take(split).collect::<String>().trim().to_string();
        let new_text: String = window.chars().skip(split).collect::<String>().trim().to_string();
        let answered: Vec<String> = {
            let history = self.chat.history();
            let users: Vec<_> = history.into_iter().filter(|m| m.role == "user").collect();
            users[users.len().saturating_sub(4)..].iter().map(|m| format!("- {}", take_chars(&m.text, 160))).collect()
        };
        let s = self.state.lock().unwrap();
        let mut parts = vec![
            format!("What you know so far: {}", if s.context.is_empty() { "(nothing yet)" } else { &s.context }),
            format!("Your earlier suggestions:\n{}", if s.items.is_empty() { "(none)".to_string() } else { s.items.iter().map(|x| format!("- {}", x.text)).collect::<Vec<_>>().join("\n") }),
        ];
        if !answered.is_empty() {
            parts.push(format!("Already answered on screen:\n{}", answered.join("\n")));
        }
        if !earlier.is_empty() {
            parts.push(format!("Transcript, earlier part:\n{earlier}"));
        }
        parts.push(format!("Transcript, NEW since your last suggestions:\n{new_text}"));
        vec![Message::new("system", system.join("\n\n")), Message::new("user", parts.join("\n\n"))]
    }

    fn emit_state(&self) {
        self.events.emit("state", &self.state());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_json_with_prose_dedupes_and_caps() {
        let (topic, context, q) = parse_suggestions("Sure! ```json\n{\"topic\":\"  Kafka  basics \",\"context\":\"Hiring for data\",\"questions\":[\"What is Kafka?\",\"what is  kafka?\",3,\"How do partitions work?\",\"A\",\"B\",\"C\"]}\n```").unwrap();
        assert_eq!(topic, "Kafka basics");
        assert_eq!(context, "Hiring for data");
        assert_eq!(q, vec!["What is Kafka?", "How do partitions work?", "A", "B"]);
        assert!(parse_suggestions("no json here").is_none());
        assert!(parse_suggestions("{\"topic\":\"x\"}").is_none());
    }

    #[test]
    fn merging_keeps_ids_of_questions_already_shown() {
        let prev = vec![Suggestion { id: "q1".into(), text: "What is Kafka?".into() }];
        let next = merge_suggestions(&prev, vec!["what is kafka?".into(), "New one?".into()]);
        assert_eq!(next[0].id, "q1");
        assert_ne!(next[1].id, "q1");
    }

    #[test]
    fn the_prompt_is_the_typescript_one() {
        assert!(SUGGEST_PROMPT.contains("Suggest up to 4"));
        assert!(SUGGEST_PROMPT.contains("Reply with JSON only"));
    }
}

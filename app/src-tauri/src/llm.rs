//! Chat and vision through the relay, or straight to the user's own OpenAI-compatible endpoint (port of
//! electron/services/llm.ts). Both speak the OpenAI wire format; streaming is server-sent events.

use crate::i18n::{t, tv};
use crate::own_key::{describe_own_key_error, reasoning_for};
use crate::settings::{OwnKey, SettingsStore};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub const RELAY_URL: &str = "https://aiprimetech.io/igpt";
/// Not a secret in the cryptographic sense (it ships inside the app): it keeps random traffic off the relay.
pub const APP_TOKEN: &str = "igpt_v1_7Qm3xLk9pZ2vT8nR4wYb6Hd1Fs5Ja0Ce";
/// The wire format needs a model name; the relay ignores it and picks one per task.
const RELAY_MODEL: &str = "relay";

pub fn relay_http_url() -> String {
    std::env::var("IGPT_RELAY_URL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| RELAY_URL.into()).trim_end_matches('/').to_string()
}

pub fn relay_ws_url() -> String {
    let http = relay_http_url();
    format!("ws{}", http.strip_prefix("http").unwrap_or(&http))
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Message {
    pub role: String,
    pub content: String,
}

impl Message {
    pub fn new(role: &str, content: impl Into<String>) -> Message {
        Message { role: role.into(), content: content.into() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Task {
    Answer,
    Auto,
    Suggest,
    Vision,
    Report,
}

impl Task {
    pub fn header(self) -> &'static str {
        match self {
            Task::Answer => "answer",
            Task::Auto => "auto",
            Task::Suggest => "suggest",
            Task::Vision => "vision",
            Task::Report => "report",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LlmResult {
    pub text: String,
    pub tokens: u64,
}

/// The relay's structured refusal: { error: { code, message, plan, limit, hours } }.
#[derive(Debug, Clone, Deserialize, Default, PartialEq)]
pub struct RelayError {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub limit: Option<f64>,
    #[serde(default)]
    pub hours: Option<Value>,
}

#[derive(Debug, Clone, Default)]
pub struct LlmError {
    pub status: Option<u16>,
    pub relay: Option<RelayError>,
    pub message: String,
    /// Already worded for the user's own endpoint (describe_own_key_error): never reworded as a relay error.
    pub own_key: bool,
    /// Cancelled by the app (a superseded check).
    pub aborted: bool,
    /// Could not connect, or timed out.
    pub network: bool,
}

impl LlmError {
    pub fn code(&self) -> &str {
        self.relay.as_ref().map(|r| r.code.as_str()).unwrap_or("")
    }
    pub fn message(msg: impl Into<String>) -> LlmError {
        LlmError { message: msg.into(), ..Default::default() }
    }
}

impl std::fmt::Display for LlmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// The relay's limit and sign-in errors in the interface language (its own English words otherwise).
fn relay_message(e: &RelayError) -> String {
    let upgrade = match e.plan.as_deref() {
        Some("free") => format!(" {}", t("Upgrade for more.")),
        Some("lite") => format!(" {}", t("Upgrade to Pro for more.")),
        Some("pro") => format!(" {}", t("Upgrade to Unlimited for more.")),
        Some("guest") => format!(" {}", t("Update Meetingly and sign in to keep going.")),
        _ => String::new(),
    };
    let n = e.limit.map(|n| format!("{}", n as i64)).unwrap_or_else(|| "0".into());
    let hours = match &e.hours {
        Some(Value::Number(h)) => h.to_string(),
        Some(Value::String(h)) => h.clone(),
        _ => String::new(),
    };
    match e.code.as_str() {
        "account_required" => t("Create a free Meetingly account to use AI answers: click Sign up free at the bottom of the panel."),
        "account_unavailable" => t("The account service is unavailable. Try again in a minute."),
        "answers_limit" => {
            if e.plan.as_deref() == Some("unlimited") {
                return t("You've reached today's fair-use limit of answers. It resets at midnight UTC.");
            }
            let base = if matches!(e.plan.as_deref(), Some("pro") | Some("lite")) {
                tv("You've used today's {n} answers.", &[("n", n)])
            } else {
                tv("You've used today's {n} free answers.", &[("n", n)])
            };
            base + &upgrade
        }
        "week_answers_limit" => tv("You've used this week's {n} free answers. They come back on Monday (UTC).", &[("n", n)]) + &upgrade,
        "listening_limit" => {
            tv("Live suggestions and auto-answer are paused: today's {hours} hours are used up. Questions you ask still work.", &[("hours", hours)]) + &upgrade
        }
        "vision_limit" => tv("You've used today's {n} screen analyses.", &[("n", n)]) + &upgrade,
        "reports_limit" => tv("You've used today's {n} meeting reports.", &[("n", n)]) + &upgrade,
        "daily_limit" => t("Today's usage limit is reached. It resets at midnight UTC.") + &upgrade,
        "busy" => t("Another request is still running. Try again in a moment."),
        "rate_limit" => t("Too many requests at once. Slow down a little."),
        "network_limit" => t("Too many free answers from this network today. It resets at midnight UTC."),
        _ => e.message.clone(),
    }
}

/// Turns relay / network failures into something a person can act on.
pub fn describe_relay_error(err: &LlmError) -> String {
    if err.own_key {
        return err.message.clone();
    }
    if let Some(r) = &err.relay {
        if !r.code.is_empty() && !r.message.is_empty() {
            return relay_message(r);
        }
    }
    match err.status {
        Some(401) => return t("This build of Meetingly is no longer accepted by the server. Please update the app."),
        Some(429) => {
            return if err.message.to_lowercase().contains("transcription") {
                t("Daily transcription limit reached. Try again tomorrow.")
            } else {
                t("Daily limit reached. Try again tomorrow.")
            }
        }
        Some(402) => return t("The service is temporarily out of credits. Try again later."),
        Some(s) if s >= 500 => return t("The Meetingly server is having trouble. Try again in a minute."),
        _ => {}
    }
    if err.network {
        return t("Cannot reach the Meetingly server. Check your internet connection.");
    }
    err.message.clone()
}

/// Receives each streamed piece of the reply (spelled out: async_trait would otherwise pin the lifetime).
pub type OnChunk = Box<dyn for<'a> FnMut(&'a str) + Send>;

/// What `chat` needs from an AI client; the tests use a fake.
#[async_trait::async_trait]
pub trait Chat: Send + Sync {
    /// Streams through `on_chunk` when given. `cancel` stops the request (the relay then stops the model too).
    async fn chat(&self, messages: Vec<Message>, on_chunk: Option<OnChunk>, task: Task, cancel: Option<CancellationToken>) -> Result<LlmResult, LlmError>;
    async fn vision(&self, base64_jpeg: &str, prompt: &str, system: Option<&str>) -> Result<LlmResult, LlmError>;
    fn language_instruction(&self, code: Option<&str>) -> String;
}

struct Route {
    url: String,
    key: String,
    model: String,
    headers: Vec<(String, String)>,
    own: Option<OwnKey>,
}

pub struct Llm {
    settings: Arc<SettingsStore>,
    http: reqwest::Client,
}

/// Headers that tell the relay who is calling: this install, this app version and the linked account.
pub fn relay_identity(settings: &SettingsStore) -> Vec<(String, String)> {
    let mut h = vec![("X-Device-Id".to_string(), settings.device_id()), ("X-Meetingly-Client".to_string(), settings.app_version().to_string())];
    if let Some(c) = settings.get().cloud {
        if !c.token.is_empty() {
            h.push(("X-Meetingly-Account".into(), c.token));
        }
    }
    h
}

impl Llm {
    pub fn new(settings: Arc<SettingsStore>) -> Llm {
        let http = reqwest::Client::builder().connect_timeout(Duration::from_secs(20)).build().expect("http client");
        Llm { settings, http }
    }

    /// Read per request: the own key can be set or removed at any time.
    fn route(&self, task: Task) -> Result<Route, LlmError> {
        match self.settings.get().own_key {
            None => {
                let mut headers = relay_identity(&self.settings);
                headers.push(("X-Meetingly-Task".into(), task.header().into()));
                Ok(Route { url: format!("{}/v1/chat/completions", relay_http_url()), key: APP_TOKEN.into(), model: RELAY_MODEL.into(), headers, own: None })
            }
            Some(own) => {
                let key = if own.key.is_empty() { String::new() } else { crate::secret_box::open(&own.key).map_err(LlmError::message)? };
                Ok(Route {
                    url: format!("{}/chat/completions", own.base_url.trim_end_matches('/')),
                    key: if key.is_empty() { "none".into() } else { key },
                    model: own.model.clone(),
                    headers: vec![],
                    own: Some(own),
                })
            }
        }
    }

    async fn send(&self, route: &Route, body: &Value, cancel: Option<&CancellationToken>) -> Result<reqwest::Response, LlmError> {
        // Like the OpenAI SDK with maxRetries 1: one retry for connection errors, 408/409/429/5xx, unless the server
        // says not to (the relay's limit refusals carry x-should-retry: false).
        let mut attempt = 0;
        loop {
            let mut req = self.http.post(&route.url).bearer_auth(&route.key).timeout(Duration::from_secs(90)).json(body);
            for (k, v) in &route.headers {
                req = req.header(k, v);
            }
            let sent = async { req.send().await };
            let result = match cancel {
                Some(c) => tokio::select! {
                    _ = c.cancelled() => return Err(LlmError { aborted: true, message: "Request was aborted.".into(), ..Default::default() }),
                    r = sent => r,
                },
                None => sent.await,
            };
            let retry_allowed = |headers: Option<&reqwest::header::HeaderMap>| headers.and_then(|h| h.get("x-should-retry")).and_then(|v| v.to_str().ok()) != Some("false");
            match result {
                Ok(res) if res.status().is_success() => return Ok(res),
                Ok(res) => {
                    let status = res.status().as_u16();
                    let retryable = matches!(status, 408 | 409 | 429) || status >= 500;
                    if attempt == 0 && retryable && retry_allowed(Some(res.headers())) {
                        attempt += 1;
                        tokio::time::sleep(Duration::from_millis(600)).await;
                        continue;
                    }
                    let text = res.text().await.unwrap_or_default();
                    let parsed: Option<Value> = serde_json::from_str(&text).ok();
                    let relay = parsed.as_ref().and_then(|v| v.get("error")).and_then(|e| serde_json::from_value::<RelayError>(e.clone()).ok());
                    let message = relay.as_ref().map(|r| r.message.clone()).filter(|m| !m.is_empty()).unwrap_or_else(|| format!("{status} {}", text.chars().take(200).collect::<String>()));
                    return Err(LlmError { status: Some(status), relay, message, ..Default::default() });
                }
                Err(e) => {
                    if attempt == 0 {
                        attempt += 1;
                        tokio::time::sleep(Duration::from_millis(600)).await;
                        continue;
                    }
                    return Err(LlmError { network: true, message: format!("Connection error: {e}"), ..Default::default() });
                }
            }
        }
    }

    fn own_error(route: &Route, err: LlmError) -> LlmError {
        match (&route.own, err.aborted) {
            (Some(own), false) => describe_own_key_error(err.status, &err.message, &own.base_url, &own.model),
            _ => err,
        }
    }
}

#[async_trait::async_trait]
impl Chat for Llm {
    fn language_instruction(&self, code: Option<&str>) -> String {
        let code = code.map(String::from).unwrap_or_else(|| self.settings.get().output_language);
        crate::shared::language(&code).instruction.clone()
    }

    async fn chat(&self, messages: Vec<Message>, mut on_chunk: Option<OnChunk>, task: Task, cancel: Option<CancellationToken>) -> Result<LlmResult, LlmError> {
        let route = self.route(task)?;
        let mut body = json!({ "model": route.model, "messages": messages });
        if route.own.is_some() {
            if let Some(effort) = reasoning_for(&route.model) {
                body["reasoning_effort"] = json!(effort);
            }
        }
        if on_chunk.is_some() {
            body["stream"] = json!(true);
            body["stream_options"] = json!({ "include_usage": true });
        }
        let res = self.send(&route, &body, cancel.as_ref()).await.map_err(|e| Self::own_error(&route, e))?;
        let Some(on_chunk) = on_chunk.as_mut() else {
            let v: Value = res.json().await.map_err(|e| Self::own_error(&route, LlmError { network: true, message: e.to_string(), ..Default::default() }))?;
            return Ok(LlmResult {
                text: v["choices"][0]["message"]["content"].as_str().unwrap_or("").to_string(),
                tokens: v["usage"]["total_tokens"].as_u64().unwrap_or(0),
            });
        };
        let mut stream = res.bytes_stream();
        let mut buf = String::new();
        let mut out = LlmResult::default();
        loop {
            let next = match &cancel {
                Some(c) => tokio::select! {
                    _ = c.cancelled() => return Err(LlmError { aborted: true, message: "Request was aborted.".into(), ..Default::default() }),
                    n = stream.next() => n,
                },
                None => stream.next().await,
            };
            let Some(chunk) = next else { break };
            let chunk = chunk.map_err(|e| Self::own_error(&route, LlmError { network: true, message: e.to_string(), ..Default::default() }))?;
            buf.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(end) = buf.find('\n') {
                let line = buf[..end].trim().to_string();
                buf.drain(..=end);
                let Some(data) = line.strip_prefix("data:") else { continue };
                let data = data.trim();
                if data == "[DONE]" {
                    continue;
                }
                let Ok(v) = serde_json::from_str::<Value>(data) else { continue };
                let delta = v["choices"][0]["delta"]["content"].as_str().unwrap_or("").to_string();
                if !delta.is_empty() {
                    out.text.push_str(&delta);
                    on_chunk(&delta);
                }
                if let Some(total) = v["usage"]["total_tokens"].as_u64() {
                    out.tokens = total;
                }
            }
        }
        Ok(out)
    }

    async fn vision(&self, base64_jpeg: &str, prompt: &str, system: Option<&str>) -> Result<LlmResult, LlmError> {
        let route = self.route(Task::Vision)?;
        let mut messages = vec![];
        if let Some(s) = system {
            messages.push(json!({ "role": "system", "content": s }));
        }
        messages.push(json!({ "role": "user", "content": [
            { "type": "text", "text": prompt },
            { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{base64_jpeg}") } }
        ]}));
        let mut body = json!({ "model": route.model, "messages": messages });
        if route.own.is_some() {
            if let Some(effort) = reasoning_for(&route.model) {
                body["reasoning_effort"] = json!(effort);
            }
        }
        let res = self.send(&route, &body, None).await.map_err(|e| Self::own_error(&route, e))?;
        let v: Value = res.json().await.map_err(|e| LlmError { network: true, message: e.to_string(), ..Default::default() })?;
        Ok(LlmResult { text: v["choices"][0]["message"]["content"].as_str().unwrap_or("").to_string(), tokens: v["usage"]["total_tokens"].as_u64().unwrap_or(0) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relay(code: &str, plan: Option<&str>, limit: f64) -> LlmError {
        LlmError {
            status: Some(429),
            relay: Some(RelayError { code: code.into(), message: "english".into(), plan: plan.map(String::from), limit: Some(limit), hours: Some(json!(4)) }),
            message: "english".into(),
            ..Default::default()
        }
    }

    #[test]
    fn words_relay_refusals_with_the_upgrade_hint() {
        assert_eq!(describe_relay_error(&relay("week_answers_limit", Some("free"), 50.0)), "You've used this week's 50 free answers. They come back on Monday (UTC). Upgrade for more.");
        assert_eq!(describe_relay_error(&relay("answers_limit", Some("pro"), 300.0)), "You've used today's 300 answers. Upgrade to Unlimited for more.");
        assert_eq!(describe_relay_error(&relay("listening_limit", Some("lite"), 0.0)), "Live suggestions and auto-answer are paused: today's 4 hours are used up. Questions you ask still work. Upgrade to Pro for more.");
        assert_eq!(describe_relay_error(&relay("busy", None, 0.0)), "Another request is still running. Try again in a moment.");
    }

    #[test]
    fn words_plain_failures() {
        assert_eq!(describe_relay_error(&LlmError { status: Some(503), ..Default::default() }), "The Meetingly server is having trouble. Try again in a minute.");
        assert_eq!(describe_relay_error(&LlmError { network: true, ..Default::default() }), "Cannot reach the Meetingly server. Check your internet connection.");
        let own = LlmError { own_key: true, message: "api.openai.com rejected the API key.".into(), status: Some(401), ..Default::default() };
        assert_eq!(describe_relay_error(&own), "api.openai.com rejected the API key.");
    }

    #[test]
    fn relay_ws_url_swaps_the_scheme() {
        assert_eq!(relay_ws_url(), "wss://aiprimetech.io/igpt");
    }
}

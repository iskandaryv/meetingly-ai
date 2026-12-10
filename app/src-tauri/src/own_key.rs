//! "Use your own API key" (port of electron/services/ownKey.ts): list the endpoint's models, check a choice with
//! one tiny request, save it sealed with the OS keychain. The key never reaches the renderer and never syncs.

use crate::i18n::{t, tv};
use crate::llm::LlmError;
use crate::settings::{Origin, SettingsStore};
use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

/// The base URL as people paste it: with or without a trailing slash or /chat/completions.
pub fn normalize_base_url(url: &str) -> String {
    let u = url.trim().trim_end_matches('/');
    u.strip_suffix("/chat/completions").unwrap_or(u).to_string()
}

pub fn host_of(url: &str) -> String {
    reqwest::Url::parse(url).ok().and_then(|u| u.host_str().map(|h| match u.port() { Some(p) => format!("{h}:{p}"), None => h.to_string() })).unwrap_or_else(|| url.to_string())
}

/// gpt-5.x and o-series models think before answering; low effort keeps answers fast. Other models reject it.
pub fn reasoning_for(model: &str) -> Option<&'static str> {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(gpt-5|o[1-9])").unwrap());
    let name = model.rsplit('/').next().unwrap_or(model);
    RE.is_match(name).then_some("low")
}

/// A provider error in words a person can act on; marked so the relay's wording is never applied to it.
pub fn describe_own_key_error(status: Option<u16>, raw: &str, base_url: &str, model: &str) -> LlmError {
    let host = host_of(base_url);
    let detail: String = raw.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
    let message = match status {
        Some(401) | Some(403) => tv("{host} rejected the API key. Check the key and try again.", &[("host", host)]),
        Some(404) => tv("{host} answered 404: check the API address and the model name ({model}).", &[("host", host), ("model", model.into())]),
        Some(429) => tv("{host} says you are over your rate limit or out of credits.", &[("host", host)]),
        Some(s) => tv("{host} answered with an error ({status}): {detail}", &[("host", host), ("status", s.to_string()), ("detail", detail)]),
        None => tv("Cannot reach {host}: {detail}", &[("host", host), ("detail", detail)]),
    };
    LlmError { status, message, own_key: true, ..Default::default() }
}

/// The model ids of a /models answer, sorted. AI/ML API lists every model it serves (images, video, speech…)
/// and names the endpoint in `type`; only its chat models answer here.
pub fn model_ids(body: &Value, base_url: &str) -> Vec<String> {
    let chat_only = host_of(base_url) == "api.aimlapi.com";
    let mut ids: Vec<String> = body["data"].as_array().map(|a| a.iter().filter(|m| !chat_only || m["type"] == "openai/chat-completions").filter_map(|m| m["id"].as_str().map(String::from)).collect()).unwrap_or_default();
    ids.sort();
    ids
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnKeyInput {
    pub base_url: String,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub model: Option<String>,
}

pub struct OwnKeyService {
    settings: Arc<SettingsStore>,
    http: reqwest::Client,
}

impl OwnKeyService {
    pub fn new(settings: Arc<SettingsStore>) -> OwnKeyService {
        OwnKeyService { settings, http: reqwest::Client::new() }
    }

    /// The key to use: the one typed now, else the saved one when the endpoint is unchanged.
    fn key_for(&self, input: &OwnKeyInput) -> Result<String, String> {
        if !input.key.trim().is_empty() {
            return Ok(input.key.trim().to_string());
        }
        match self.settings.get().own_key {
            Some(saved) if !saved.key.is_empty() && normalize_base_url(&saved.base_url) == normalize_base_url(&input.base_url) => crate::secret_box::open(&saved.key),
            _ => Ok(String::new()),
        }
    }

    pub async fn models(&self, input: OwnKeyInput) -> Result<Vec<String>, String> {
        let base = normalize_base_url(&input.base_url);
        let key = self.key_for(&input)?;
        let mut req = self.http.get(format!("{base}/models")).timeout(Duration::from_secs(15));
        if !key.is_empty() {
            req = req.bearer_auth(&key);
        }
        let res = req.send().await.map_err(|e| describe_own_key_error(None, &e.to_string(), &base, "").message)?;
        if !res.status().is_success() {
            let status = res.status().as_u16();
            let text = res.text().await.unwrap_or_default();
            return Err(describe_own_key_error(Some(status), &text, &base, "").message);
        }
        let body: Value = res.json().await.map_err(|e| e.to_string())?;
        Ok(model_ids(&body, &base))
    }

    /// Checks the address, key and model with a one-word request, then saves them.
    pub async fn save(&self, input: OwnKeyInput) -> Result<(), String> {
        static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^https?://[^/]+").unwrap());
        let base_url = normalize_base_url(&input.base_url);
        if !ADDRESS.is_match(&base_url) {
            return Err(t("Enter the API address, starting with https://"));
        }
        let model = input.model.clone().unwrap_or_default().trim().to_string();
        if model.is_empty() {
            return Err(t("Choose a model."));
        }
        let key = self.key_for(&input)?;
        // Seal before the billable check: an unavailable keychain must not leave the secret in plain text.
        let stored = if key.is_empty() { String::new() } else { crate::secret_box::seal(&key)? };
        let mut body = json!({ "model": model, "messages": [{ "role": "user", "content": "Reply with the word OK." }] });
        if let Some(effort) = reasoning_for(&model) {
            body["reasoning_effort"] = json!(effort);
        }
        let res = self
            .http
            .post(format!("{base_url}/chat/completions"))
            .bearer_auth(if key.is_empty() { "none" } else { &key })
            .timeout(Duration::from_secs(30))
            .json(&body)
            .send()
            .await
            .map_err(|e| describe_own_key_error(None, &e.to_string(), &base_url, &model).message)?;
        if !res.status().is_success() {
            let status = res.status().as_u16();
            let text = res.text().await.unwrap_or_default();
            let detail = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["error"]["message"].as_str().map(String::from)).unwrap_or(text);
            return Err(describe_own_key_error(Some(status), &detail, &base_url, &model).message);
        }
        self.settings.update(&json!({ "ownKey": { "baseUrl": base_url, "model": model, "key": stored } }), Origin::Local);
        Ok(())
    }

    pub fn clear(&self) {
        self.settings.update(&json!({ "ownKey": null }), Origin::Local);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_urls_as_people_paste_them() {
        assert_eq!(normalize_base_url(" https://api.openai.com/v1/chat/completions/ "), "https://api.openai.com/v1");
        assert_eq!(host_of("http://localhost:11434/v1"), "localhost:11434");
    }

    #[test]
    fn reasoning_effort_only_for_reasoning_models() {
        assert_eq!(reasoning_for("openai/gpt-5.5"), Some("low"));
        assert_eq!(reasoning_for("o3-mini"), Some("low"));
        assert_eq!(reasoning_for("llama3.1"), None);
    }

    #[test]
    fn provider_errors_in_plain_words() {
        let e = describe_own_key_error(Some(404), "nope", "https://openrouter.ai/api/v1", "x/y");
        assert_eq!(e.message, "openrouter.ai answered 404: check the API address and the model name (x/y).");
        assert!(e.own_key);
    }

    #[test]
    fn aimlapi_lists_only_chat_models_and_others_keep_theirs() {
        let body = json!({ "data": [
            { "id": "openai/gpt-4o-mini", "type": "openai/chat-completions" },
            { "id": "flux/schnell", "type": "openai/image-generations" },
            { "id": "google/gemini-flash", "type": "openai/chat-completions" },
        ] });
        assert_eq!(model_ids(&body, "https://api.aimlapi.com/v1"), ["google/gemini-flash", "openai/gpt-4o-mini"]);
        assert_eq!(model_ids(&body, "https://openrouter.ai/api/v1").len(), 3);
    }
}

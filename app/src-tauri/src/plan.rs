//! The account's plan and today's usage as the relay counts it, GET /v1/usage (port of electron/services/plan.ts).
//! Refreshed every 5 minutes and whenever something may have changed it. Events: "state".

use crate::events::Events;
use crate::llm::{relay_http_url, relay_identity, APP_TOKEN};
use crate::settings::SettingsStore;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const REFRESH: Duration = Duration::from_secs(5 * 60);

pub struct PlanService {
    settings: Arc<SettingsStore>,
    state: Mutex<Value>,
    /// Bumped by each refresh_soon: only the newest scheduled refresh runs.
    pending: Mutex<u64>,
    http: reqwest::Client,
    pub events: Events,
}

impl PlanService {
    pub fn new(settings: Arc<SettingsStore>) -> Arc<PlanService> {
        Arc::new(PlanService { settings, state: Mutex::new(json!({ "status": "unknown" })), pending: Mutex::new(0), http: reqwest::Client::new(), events: Events::default() })
    }

    pub fn state(&self) -> Value {
        self.state.lock().unwrap().clone()
    }

    pub fn status(&self) -> String {
        self.state.lock().unwrap()["status"].as_str().unwrap_or("unknown").to_string()
    }

    pub fn plan_name(&self) -> Option<String> {
        self.state.lock().unwrap()["plan"].as_str().map(String::from)
    }

    /// Hands-free answering is part of Lite, Pro and Unlimited, and always works with the user's own key.
    pub fn auto_answer_allowed(&self) -> bool {
        let s = self.state.lock().unwrap();
        s["status"] == "own-key" || (s["status"] == "ok" && matches!(s["plan"].as_str(), Some("lite" | "pro" | "unlimited")))
    }

    pub fn start(self: &Arc<Self>) {
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                me.refresh().await;
                tokio::time::sleep(REFRESH).await;
            }
        });
    }

    /// Refresh a moment from now; repeated calls within the delay collapse into one request.
    pub fn refresh_soon(self: &Arc<Self>, delay: Duration) {
        let ticket = {
            let mut p = self.pending.lock().unwrap();
            *p += 1;
            *p
        };
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(delay).await;
            if *me.pending.lock().unwrap() == ticket {
                me.refresh().await;
            }
        });
    }

    pub async fn refresh(&self) -> Value {
        // With the user's own key, answers never touch the relay: no plan, no counts.
        if self.settings.get().own_key.is_some() {
            self.set(json!({ "status": "own-key" }));
            return self.state();
        }
        let mut req = self.http.get(format!("{}/v1/usage", relay_http_url())).bearer_auth(APP_TOKEN).timeout(Duration::from_secs(15));
        for (k, v) in relay_identity(&self.settings) {
            req = req.header(k, v);
        }
        let current = self.status();
        let offline = current == "unknown" || current == "own-key";
        match req.send().await {
            Ok(res) if res.status().as_u16() == 200 => {
                let body: Value = res.json().await.unwrap_or_default();
                self.set(json!({
                    "status": "ok", "plan": body["plan"], "used": body["used"], "limits": body["limits"], "resetAt": body["resetAt"],
                    "answersPer": if body["answersPer"] == "week" { "week" } else { "day" }
                }));
            }
            Ok(res) if res.status().as_u16() == 401 => self.set(json!({ "status": "signed-out" })),
            _ if offline => self.set(json!({ "status": "offline" })),
            _ => {}
        }
        self.state()
    }

    fn set(&self, state: Value) {
        *self.state.lock().unwrap() = state.clone();
        self.events.emit("state", &state);
    }
}

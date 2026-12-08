//! Keeps this device in step with the user's account (port of electron/services/cloud.ts): settings and prompts in
//! both directions, meetings uploaded, changes from other devices and the dashboard applied live over an event
//! stream. Losing the connection retries on its own; every reconnect reconciles.
//! Fixed on the way: a meeting changed while its upload was in flight is no longer overwritten with the older copy
//! (that left long meetings on "Generating…").
//!
//! Events: "state" (CloudState)

use crate::events::Events;
use crate::i18n::{t, tv};
use crate::meetings::{now_ms, Meeting, MeetingStore, Segment};
use crate::settings::{CloudAccount, Origin, SettingsStore};
use crate::shared::SHARED;
use futures_util::StreamExt;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const POLL: Duration = Duration::from_secs(2);
const LINK_TIMEOUT_MS: f64 = 10.0 * 60_000.0;
const PUSH_DEBOUNCE: Duration = Duration::from_millis(800);
const RECONCILE: Duration = Duration::from_secs(5 * 60);
const RETRY_MS: [u64; 4] = [5_000, 15_000, 30_000, 60_000];

pub type OpenExternal = Arc<dyn Fn(String) + Send + Sync>;

struct Linking {
    code: String,
    url: String,
    deadline: f64,
}

#[derive(Default)]
struct State {
    online: bool,
    status: String,
    error: Option<String>,
    last_sync: Option<f64>,
    linking: Option<Linking>,
    link_ticket: u64,
    applying_remote: bool,
    push_ticket: u64,
    /// Bumped on every disconnect: timers and the event stream of an older connection stop.
    connection: u64,
    retries: usize,
    server_settings_json: Option<String>,
    last_prompts_json: String,
    remote_updated: HashMap<String, f64>,
    meetings_since: Option<String>,
}

pub struct CloudSync {
    settings: Arc<SettingsStore>,
    meetings: Arc<MeetingStore>,
    app_version: String,
    open_external: OpenExternal,
    cloud_url: Option<String>,
    http: reqwest::Client,
    state: Mutex<State>,
    pub events: Events,
}

#[derive(Debug)]
struct CloudError {
    status: u16,
    message: String,
}

fn cloud_url(base: Option<&str>) -> String {
    base.filter(|b| !b.is_empty()).unwrap_or(&SHARED.cloud_url).trim_end_matches('/').to_string()
}

fn web_page(page: &str) -> &'static str {
    match page {
        "billing" => "/dashboard/plan",
        "meetings" => "/dashboard/meetings",
        "guide" => "/dashboard/guide",
        _ => "/dashboard",
    }
}

fn platform() -> &'static str {
    if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    }
}

fn parse_time(s: &str) -> f64 {
    chrono::DateTime::parse_from_rfc3339(s).map(|d| d.timestamp_millis() as f64).unwrap_or(f64::NAN)
}

impl CloudSync {
    pub fn new(settings: Arc<SettingsStore>, meetings: Arc<MeetingStore>, app_version: String, open_external: OpenExternal) -> Arc<CloudSync> {
        let me = Arc::new(CloudSync {
            settings: settings.clone(),
            meetings: meetings.clone(),
            app_version,
            open_external,
            cloud_url: std::env::var("IGPT_CLOUD_URL").ok().filter(|s| !s.is_empty()),
            http: reqwest::Client::builder().connect_timeout(Duration::from_secs(20)).build().expect("http client"),
            state: Mutex::new(State { status: "off".into(), ..Default::default() }),
            events: Events::default(),
        });
        let weak = Arc::downgrade(&me);
        settings.on_change(move |_s, origin| {
            if let Some(me) = weak.upgrade() {
                if origin == Origin::Cloud || !me.state.lock().unwrap().online {
                    return;
                }
                me.schedule_push();
            }
        });
        let weak = Arc::downgrade(&me);
        meetings.on_changed(move |quiet| {
            if let Some(me) = weak.upgrade() {
                if !quiet && me.state.lock().unwrap().online {
                    me.schedule_push();
                }
            }
        });
        me
    }

    pub fn state(&self) -> Value {
        let account = self.settings.get().cloud;
        let s = self.state.lock().unwrap();
        let mut v = json!({ "status": s.status });
        if let Some(a) = account {
            v["email"] = json!(a.email);
        }
        if let Some(l) = &s.linking {
            v["code"] = json!(l.code);
            v["linkUrl"] = json!(l.url);
        }
        if let Some(t) = s.last_sync {
            v["lastSync"] = json!(t);
        }
        if let Some(e) = &s.error {
            v["error"] = json!(e);
        }
        v
    }

    /// Called once at startup: reconnect if an account is linked.
    pub async fn start(self: &Arc<Self>) {
        if let Some(account) = self.settings.get().cloud {
            self.connect(account).await;
        }
    }

    /// Starts linking in the browser; while a code is pending, opens its page again.
    pub async fn link_start(self: &Arc<Self>) -> Result<Value, String> {
        if let Some(url) = self.state.lock().unwrap().linking.as_ref().map(|l| l.url.clone()) {
            (self.open_external)(url);
            return Ok(self.state());
        }
        let base = cloud_url(self.cloud_url.as_deref());
        let host = hostname();
        let res = self
            .http
            .post(format!("{base}/api/app/link/start"))
            .json(&json!({ "deviceId": self.settings.device_id(), "name": host, "platform": platform(), "appVersion": self.app_version }))
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !res.status().is_success() {
            return Err(tv("Account service unavailable (HTTP {status})", &[("status", res.status().as_u16().to_string())]));
        }
        let body: Value = res.json().await.map_err(|e| e.to_string())?;
        let (code, url) = (body["code"].as_str().unwrap_or("").to_string(), body["url"].as_str().unwrap_or("").to_string());
        let ticket = {
            let mut s = self.state.lock().unwrap();
            s.link_ticket += 1;
            s.linking = Some(Linking { code, url: url.clone(), deadline: now_ms() + LINK_TIMEOUT_MS });
            s.link_ticket
        };
        self.set_status("linking");
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(POLL).await;
                if me.state.lock().unwrap().link_ticket != ticket {
                    return;
                }
                me.poll_link().await;
            }
        });
        (self.open_external)(url);
        Ok(self.state())
    }

    pub fn link_cancel(&self) -> Value {
        self.stop_linking();
        let status = if self.settings.get().cloud.is_some() { "offline" } else { "off" };
        self.set_status(status);
        self.state()
    }

    pub async fn unlink(self: &Arc<Self>) -> Value {
        self.stop_linking();
        self.disconnect();
        // Best effort: revoke this device's token on the account.
        if self.settings.get().cloud.is_some() {
            let _ = self.api("DELETE", "/api/app/device", None).await;
        }
        self.forget("off");
        self.state()
    }

    /// Opens the web dashboard, signed in when this device is linked.
    pub async fn open_web(&self, page: &str) {
        let account = self.settings.get().cloud;
        let base = cloud_url(self.cloud_url.as_deref().or(account.as_ref().map(|a| a.url.as_str())));
        let next = web_page(page);
        if account.is_none() {
            return (self.open_external)(format!("{base}{next}"));
        }
        match self.api("POST", "/api/app/web-login", Some(json!({ "next": next }))).await {
            Ok(v) if v["url"].is_string() => (self.open_external)(v["url"].as_str().unwrap().to_string()),
            // Not reachable right now: the plain page, which asks to sign in.
            _ => (self.open_external)(format!("{base}{next}")),
        }
    }

    pub async fn sync_now(self: &Arc<Self>) -> Value {
        let Some(account) = self.settings.get().cloud else { return self.state() };
        if self.state.lock().unwrap().online {
            if let Err(e) = self.reconcile().await {
                self.fail(e);
            }
        } else {
            self.connect(account).await;
        }
        self.state()
    }

    // ---------------------------------------------------------------- linking

    async fn poll_link(self: &Arc<Self>) {
        let (code, deadline) = match self.state.lock().unwrap().linking.as_ref() {
            Some(l) => (l.code.clone(), l.deadline),
            None => return,
        };
        let fallback = if self.settings.get().cloud.is_some() { "offline" } else { "off" };
        if now_ms() > deadline {
            self.stop_linking();
            self.state.lock().unwrap().error = Some(t("The code expired before the browser confirmed it."));
            self.set_status(fallback);
            return;
        }
        let base = cloud_url(self.cloud_url.as_deref());
        let res = match self.http.get(format!("{base}/api/app/link/poll?code={code}&deviceId={}", self.settings.device_id())).timeout(Duration::from_secs(30)).send().await {
            Ok(r) if r.status().is_success() => r,
            Ok(_) => return,
            Err(e) => return crate::warn!("cloud", "link poll failed: {e}"),
        };
        let Ok(body) = res.json::<Value>().await else { return };
        if body["pending"] == true {
            return;
        }
        self.stop_linking();
        let (Some(token), Some(user)) = (body["token"].as_str(), body.get("user").filter(|u| u.is_object())) else {
            self.state.lock().unwrap().error = Some(t("The code expired. Start again."));
            return self.set_status(fallback);
        };
        if body["expired"] == true {
            self.state.lock().unwrap().error = Some(t("The code expired. Start again."));
            return self.set_status(fallback);
        }
        let account = CloudAccount {
            url: base,
            token: token.into(),
            user_id: user["id"].as_str().unwrap_or("").into(),
            email: user["email"].as_str().unwrap_or("").into(),
            name: user["name"].as_str().map(String::from),
            linked_at: now_ms(),
        };
        // Uploaded copies may belong to another account: match meetings by their local id again.
        for m in self.meetings.list() {
            if m.remote_id.is_some() {
                self.meetings.update(&m.id, true, |x| x.remote_id = None);
            }
        }
        self.settings.update(&json!({ "cloud": account }), Origin::Cloud);
        self.connect(account).await;
    }

    fn stop_linking(&self) {
        let mut s = self.state.lock().unwrap();
        s.linking = None;
        s.link_ticket += 1;
    }

    // ------------------------------------------------------------- connection

    fn base(&self) -> String {
        let account = self.settings.get().cloud;
        cloud_url(self.cloud_url.as_deref().or(account.as_ref().map(|a| a.url.as_str())))
    }

    async fn api(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, CloudError> {
        let token = self.settings.get().cloud.map(|c| c.token).unwrap_or_default();
        let method = reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET);
        let mut req = self.http.request(method, format!("{}{path}", self.base())).bearer_auth(token).timeout(Duration::from_secs(60));
        if let Some(b) = body {
            req = req.json(&b);
        }
        let res = req.send().await.map_err(|e| CloudError { status: 0, message: e.to_string() })?;
        let status = res.status().as_u16();
        let data: Value = res.json().await.unwrap_or_else(|_| json!({}));
        if !(200..300).contains(&status) {
            let message = data["message"].as_str().map(String::from).unwrap_or_else(|| tv("Account service unavailable (HTTP {status})", &[("status", status.to_string())]));
            return Err(CloudError { status, message });
        }
        Ok(data)
    }

    fn connect(self: &Arc<Self>, account: CloudAccount) -> futures_util::future::BoxFuture<'static, ()> {
        let me = self.clone();
        Box::pin(async move {
            me.disconnect();
            let connection = me.state.lock().unwrap().connection;
            let path = format!("/api/app/me?deviceId={}&appVersion={}", me.settings.device_id(), urlencode(&me.app_version));
            let result: Result<(), CloudError> = async {
                let info = me.api("GET", &path, None).await?;
                if info["linked"] != true {
                    return Err(CloudError { status: 401, message: t("This device was disconnected from the account in the web dashboard.") });
                }
                let email = info["user"]["email"].as_str().unwrap_or("");
                if email != account.email {
                    let mut a = account.clone();
                    a.email = email.into();
                    a.name = info["user"]["name"].as_str().map(String::from);
                    me.settings.update(&json!({ "cloud": a }), Origin::Cloud);
                }
                me.reconcile().await?;
                Ok(())
            }
            .await;
            match result {
                Ok(()) => {
                    if me.state.lock().unwrap().connection != connection {
                        return;
                    }
                    me.open_events(connection);
                    let timer = me.clone();
                    tokio::spawn(async move {
                        loop {
                            tokio::time::sleep(RECONCILE).await;
                            if timer.state.lock().unwrap().connection != connection {
                                return;
                            }
                            if let Err(e) = timer.reconcile().await {
                                timer.fail(e);
                            }
                        }
                    });
                    {
                        let mut s = me.state.lock().unwrap();
                        s.online = true;
                        s.retries = 0;
                        s.error = None;
                    }
                    me.set_status("online");
                }
                Err(e) if e.status == 401 => {
                    let msg = if e.message == t("This device was disconnected from the account in the web dashboard.") { e.message } else { t("Signed out on the server. Connect the account again.") };
                    me.signed_out(msg);
                }
                Err(e) => me.fail(e),
            }
        })
    }

    /// The account no longer accepts this device: drop the link, keep everything local.
    fn signed_out(&self, message: String) {
        self.disconnect();
        self.state.lock().unwrap().error = Some(message);
        self.forget("off");
    }

    fn forget(&self, status: &str) {
        {
            let mut s = self.state.lock().unwrap();
            s.online = false;
            s.server_settings_json = None;
            s.last_prompts_json.clear();
            s.remote_updated.clear();
            s.meetings_since = None;
        }
        self.settings.update(&json!({ "cloud": null }), Origin::Cloud);
        self.set_status(status);
    }

    fn disconnect(&self) {
        let mut s = self.state.lock().unwrap();
        s.online = false;
        s.connection += 1;
        s.push_ticket += 1;
    }

    /// Live changes from the account over server-sent events. Reconnects by itself; each reconnect reconciles.
    fn open_events(self: &Arc<Self>, connection: u64) {
        let me = self.clone();
        tokio::spawn(async move {
            let mut opened = false;
            loop {
                if me.state.lock().unwrap().connection != connection {
                    return;
                }
                let token = me.settings.get().cloud.map(|c| c.token).unwrap_or_default();
                let res = me.http.get(format!("{}/api/app/events", me.base())).bearer_auth(token).header("Accept", "text/event-stream").send().await;
                match res {
                    Ok(r) if r.status().as_u16() == 401 => return me.signed_out(t("Signed out on the server. Connect the account again.")),
                    Ok(r) if r.status().is_success() => {
                        let mut stream = r.bytes_stream();
                        let mut buf = String::new();
                        let (mut event, mut data) = (String::new(), String::new());
                        while let Some(Ok(chunk)) = stream.next().await {
                            if me.state.lock().unwrap().connection != connection {
                                return;
                            }
                            buf.push_str(&String::from_utf8_lossy(&chunk));
                            while let Some(end) = buf.find('\n') {
                                let line = buf[..end].trim_end_matches('\r').to_string();
                                buf.drain(..=end);
                                if line.is_empty() {
                                    if !event.is_empty() || !data.is_empty() {
                                        me.on_event(if event.is_empty() { "message" } else { &event }, &data, &mut opened);
                                    }
                                    event.clear();
                                    data.clear();
                                } else if let Some(v) = line.strip_prefix("event:") {
                                    event = v.trim().to_string();
                                } else if let Some(v) = line.strip_prefix("data:") {
                                    if !data.is_empty() {
                                        data.push('\n');
                                    }
                                    data.push_str(v.strip_prefix(' ').unwrap_or(v));
                                }
                            }
                        }
                    }
                    Ok(_) => return me.fail(CloudError { status: 0, message: t("Lost the connection to the account.") }),
                    Err(_) => {}
                }
                // The stream dropped: reconnect like EventSource does, after a short pause.
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        });
    }

    fn on_event(self: &Arc<Self>, event: &str, data: &str, opened: &mut bool) {
        let parsed: Value = match serde_json::from_str(data) {
            Ok(v) => v,
            Err(e) if event != "ready" => return crate::warn!("cloud", "{event} event failed: {e}"),
            Err(_) => Value::Null,
        };
        match event {
            "ready" => {
                if *opened {
                    let me = self.clone();
                    tokio::spawn(async move {
                        if let Err(e) = me.reconcile().await {
                            me.fail(e);
                        }
                    });
                }
                *opened = true;
            }
            "profile" => self.apply_remote_profile(&parsed),
            "prompts" => {
                if let Some(list) = parsed["prompts"].as_array().filter(|l| !l.is_empty()) {
                    self.apply_remote_prompts(list);
                }
            }
            "meeting" => self.import_meeting(&parsed),
            "meeting-delete" => {
                if let Some(local) = parsed["localId"].as_str() {
                    self.state.lock().unwrap().remote_updated.remove(local);
                    self.meetings.delete(local);
                }
            }
            "unlinked" => self.signed_out(t("This device was disconnected from the account in the web dashboard.")),
            _ => {}
        }
    }

    // --------------------------------------------------------------- syncing

    /// Full two-way pass: profile, prompts, meetings. Safe to run repeatedly.
    async fn reconcile(self: &Arc<Self>) -> Result<(), CloudError> {
        if self.settings.get().cloud.is_none() {
            return Ok(());
        }
        // Profile: the server copy wins when it exists, otherwise seed it from this device.
        let profile = self.api("GET", "/api/app/profile", None).await?;
        if profile["profile"].is_object() {
            self.apply_remote_profile(&profile["profile"]);
        } else {
            self.push_profile(true).await?;
        }
        // Prompts: the server copy wins when it has any, otherwise upload ours.
        let prompts = self.api("GET", "/api/app/prompts", None).await?;
        match prompts["prompts"].as_array().filter(|l| !l.is_empty()) {
            Some(list) => self.apply_remote_prompts(list),
            None => self.push_prompts(true).await?,
        }
        // Meetings: upload what changed here, then take what changed elsewhere.
        let since = self.state.lock().unwrap().meetings_since.clone();
        let path = match &since {
            Some(s) => format!("/api/app/meetings?since={}", urlencode(s)),
            None => "/api/app/meetings".to_string(),
        };
        let page = self.api("GET", &path, None).await?;
        let index = page["index"].as_array().cloned().unwrap_or_default();
        let known: std::collections::HashSet<String> = index.iter().filter_map(|r| r["id"].as_str().map(String::from)).collect();
        self.state.lock().unwrap().remote_updated = index.iter().filter_map(|r| Some((r["localId"].as_str()?.to_string(), parse_time(r["updated"].as_str()?)))).collect();
        for m in self.meetings.list() {
            // Deleted elsewhere (the dashboard or another device): drop the local copy too.
            if let Some(remote) = &m.remote_id {
                if !known.contains(remote) {
                    self.meetings.delete(&m.id);
                }
            }
        }
        self.push_meetings().await;
        for r in page["items"].as_array().cloned().unwrap_or_default() {
            self.import_meeting(&r);
        }
        {
            let mut s = self.state.lock().unwrap();
            s.meetings_since = page["syncedAt"].as_str().map(String::from);
            s.last_sync = Some(now_ms());
        }
        self.emit_state();
        Ok(())
    }

    fn local_cloud_settings(&self) -> Value {
        let s = serde_json::to_value(self.settings.get()).unwrap_or_default();
        let mut out = Map::new();
        for k in &SHARED.cloud_setting_keys {
            out.insert(k.clone(), s.get(k).cloned().unwrap_or(Value::Null));
        }
        Value::Object(out)
    }

    fn apply_remote_profile(&self, profile: &Value) {
        let remote = profile.get("settings").filter(|s| s.is_object()).cloned().unwrap_or_else(|| json!({}));
        self.state.lock().unwrap().server_settings_json = Some(remote.to_string());
        let local = self.local_cloud_settings();
        let mut patch = Map::new();
        for k in &SHARED.cloud_setting_keys {
            if let Some(v) = remote.get(k) {
                if Some(v) != local.get(k) {
                    patch.insert(k.clone(), v.clone());
                }
            }
        }
        if patch.is_empty() {
            return;
        }
        self.state.lock().unwrap().applying_remote = true;
        self.settings.update(&Value::Object(patch), Origin::Cloud);
        self.state.lock().unwrap().applying_remote = false;
    }

    fn apply_remote_prompts(&self, remote: &[Value]) {
        let prompts: Vec<Value> = remote
            .iter()
            .map(|r| json!({ "id": r["id"], "title": r["title"], "content": r["content"], "notes": r["notes"].as_str().unwrap_or("") }))
            .collect();
        let active = remote.iter().find(|r| r["active"] == true).or(remote.first()).map(|r| r["id"].clone()).unwrap_or(Value::Null);
        let json = json!({ "prompts": prompts, "active": active }).to_string();
        {
            let mut s = self.state.lock().unwrap();
            if json == s.last_prompts_json {
                return;
            }
            s.last_prompts_json = json;
        }
        // The settings store upgrades a prompt still on an earlier built-in text (settings::normalize).
        self.settings.update(&json!({ "prompts": prompts, "activePromptId": active }), Origin::Cloud);
    }

    fn schedule_push(self: &Arc<Self>) {
        let ticket = {
            let mut s = self.state.lock().unwrap();
            s.push_ticket += 1;
            s.push_ticket
        };
        let me = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(PUSH_DEBOUNCE).await;
            if me.state.lock().unwrap().push_ticket != ticket {
                return;
            }
            if let Err(e) = me.push().await {
                me.fail(e);
            }
        });
    }

    async fn push(self: &Arc<Self>) -> Result<(), CloudError> {
        {
            let s = self.state.lock().unwrap();
            if !s.online || s.applying_remote {
                return Ok(());
            }
        }
        self.push_profile(false).await?;
        self.push_prompts(false).await?;
        self.push_meetings().await;
        self.state.lock().unwrap().last_sync = Some(now_ms());
        self.emit_state();
        Ok(())
    }

    async fn push_profile(&self, initial: bool) -> Result<(), CloudError> {
        let local = self.local_cloud_settings();
        if !initial && Some(local.to_string()) == self.state.lock().unwrap().server_settings_json {
            return Ok(());
        }
        let res = self.api("PUT", "/api/app/profile", Some(json!({ "settings": local }))).await?;
        self.state.lock().unwrap().server_settings_json = Some(res["profile"]["settings"].as_object().map(|o| Value::Object(o.clone())).unwrap_or_else(|| json!({})).to_string());
        Ok(())
    }

    /// Mirrors the local prompts to the account; new prompts take the ids the server gives them.
    async fn push_prompts(&self, initial: bool) -> Result<(), CloudError> {
        let s = self.settings.get();
        let json_now = json!({ "prompts": s.prompts, "active": s.active_prompt_id }).to_string();
        if !initial && json_now == self.state.lock().unwrap().last_prompts_json {
            return Ok(());
        }
        let body: Vec<Value> = s
            .prompts
            .iter()
            .map(|p| json!({ "id": p.id, "title": p.title, "content": p.content, "notes": p.notes.clone().unwrap_or_default(), "active": Some(&p.id) == s.active_prompt_id.as_ref() }))
            .collect();
        let res = self.api("PUT", "/api/app/prompts", Some(json!({ "prompts": body }))).await?;
        let stored = res["prompts"].as_array().cloned().unwrap_or_default();
        // The reply is in the same order as sent.
        let mut next = s.prompts.clone();
        for (i, p) in next.iter_mut().enumerate() {
            if let Some(id) = stored.get(i).and_then(|r| r["id"].as_str()) {
                p.id = id.to_string();
            }
        }
        let active_index = s.prompts.iter().position(|p| Some(&p.id) == s.active_prompt_id.as_ref());
        let next_active = active_index.map(|i| next[i].id.clone()).or(s.active_prompt_id.clone());
        self.state.lock().unwrap().last_prompts_json = json!({ "prompts": next, "active": next_active }).to_string();
        if next.iter().zip(s.prompts.iter()).any(|(a, b)| a.id != b.id) {
            self.settings.update(&json!({ "prompts": next, "activePromptId": next_active }), Origin::Cloud);
        }
        Ok(())
    }

    /// Uploads meetings the account doesn't have yet, and ones changed here after the account's copy.
    async fn push_meetings(&self) {
        for listed in self.meetings.list() {
            if listed.is_local_only() {
                continue; // recorded with "Keep meetings on this computer": never uploaded
            }
            if listed.status == "processing" && listed.remote_id.is_some() {
                continue; // wait for the report
            }
            let remote = self.state.lock().unwrap().remote_updated.get(&listed.id).copied();
            if listed.remote_id.is_some() && remote.map_or(true, |r| listed.updated_at <= r + 1000.0) {
                continue;
            }
            // A copy that changed while it was uploading (its report landed) is sent again at once: left for later, the
            // server's newer time hid it and the meeting stayed on "processing".
            let mut m = listed;
            for _attempt in 0..3 {
                let body = json!({
                    "deviceId": self.settings.device_id(), "title": m.title, "startTime": m.start_time, "endTime": m.end_time,
                    "duration": m.duration, "language": m.language, "status": m.status, "transcript": m.transcript,
                    "fullTranscriptText": m.full_transcript_text, "summary": m.summary
                });
                let saved = match self.api("PUT", &format!("/api/app/meetings/{}", urlencode(&m.id)), Some(body)).await {
                    Ok(s) => s,
                    Err(e) => {
                        crate::warn!("cloud", "meeting push failed: {} {}", m.id, e.message);
                        break;
                    }
                };
                let updated = parse_time(saved["updated"].as_str().unwrap_or(""));
                self.state.lock().unwrap().remote_updated.insert(m.id.clone(), updated);
                let remote_id = saved["id"].as_str().map(String::from);
                // Onto the stored copy, never the one read before the upload. (Same-millisecond saves: content counts.)
                let mut changed = false;
                let sent = m.clone();
                let Some(current) = self.meetings.update(&m.id, true, |current| {
                    changed = current.updated_at != sent.updated_at || current.status != sent.status || current.title != sent.title || current.summary != sent.summary;
                    current.remote_id = remote_id.clone();
                    if !changed {
                        current.updated_at = updated;
                    }
                }) else {
                    break;
                };
                if !changed {
                    break;
                }
                m = current;
            }
        }
    }

    /// A meeting from another device or the dashboard, unless the local copy is newer.
    fn import_meeting(&self, r: &Value) {
        let Some(local_id) = r["localId"].as_str() else { return };
        let updated = parse_time(r["updated"].as_str().unwrap_or(""));
        self.state.lock().unwrap().remote_updated.insert(local_id.into(), updated);
        let existing = self.meetings.get(local_id);
        if let Some(e) = &existing {
            if e.updated_at > updated + 1000.0 {
                return; // changed here since; the next push sends it
            }
            // "processing" only ever comes from this device's own upload in flight: never over a finished meeting.
            if r["status"] == "processing" && e.status != "processing" {
                return;
            }
        }
        let transcript: Vec<Segment> = serde_json::from_value(r["transcript"].clone()).unwrap_or_default();
        let meeting = Meeting {
            id: local_id.into(),
            remote_id: r["id"].as_str().map(String::from),
            title: r["title"].as_str().unwrap_or("").into(),
            start_time: r["startTime"].as_f64().unwrap_or(0.0),
            end_time: r["endTime"].as_f64().unwrap_or(0.0),
            duration: r["duration"].as_f64().unwrap_or(0.0),
            transcript,
            full_transcript_text: r["fullTranscriptText"].as_str().unwrap_or("").into(),
            language: r["language"].as_str().filter(|l| !l.is_empty()).unwrap_or("en").into(),
            status: r["status"].as_str().unwrap_or("completed").into(),
            summary: r.get("summary").filter(|s| !s.is_null()).cloned(),
            local_only: None,
            created_at: existing.as_ref().map(|e| e.created_at).unwrap_or_else(|| parse_time(r["created"].as_str().unwrap_or(""))),
            updated_at: updated,
            extra: Default::default(),
        };
        if let Some(e) = &existing {
            if e.remote_id == meeting.remote_id && e.status == meeting.status && e.title == meeting.title && e.summary == meeting.summary {
                return;
            }
        }
        self.meetings.save(meeting, true);
    }

    /// Offline: say so and try again later, with growing pauses.
    fn fail(self: &Arc<Self>, err: CloudError) {
        crate::warn!("cloud", "{}", err.message);
        self.disconnect();
        let (delay, connection) = {
            let mut s = self.state.lock().unwrap();
            s.error = Some(err.message);
            let delay = RETRY_MS[s.retries.min(RETRY_MS.len() - 1)];
            s.retries += 1;
            (delay, s.connection)
        };
        self.set_status("offline");
        if self.settings.get().cloud.is_none() {
            return;
        }
        let me = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(delay)).await;
            if me.state.lock().unwrap().connection != connection {
                return;
            }
            if let Some(current) = me.settings.get().cloud {
                me.connect(current).await;
            }
        });
    }

    fn set_status(&self, status: &str) {
        self.state.lock().unwrap().status = status.into();
        self.emit_state();
    }

    fn emit_state(&self) {
        self.events.emit("state", &self.state());
    }
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn hostname() -> String {
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| {
        std::process::Command::new("hostname").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Meta;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A one-route account service: answers every PUT with the server's own time; `on_put` runs while the upload is
    /// in flight (as the real report and event stream do).
    async fn server(on_put: impl Fn(usize, &Value) + Send + Sync + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let puts = Arc::new(Mutex::new(vec![]));
        let seen = puts.clone();
        let on_put = Arc::new(on_put);
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { return };
                let (seen, on_put) = (seen.clone(), on_put.clone());
                tokio::spawn(async move {
                    let mut buf = vec![];
                    let mut chunk = [0u8; 65536];
                    let body = loop {
                        let n = sock.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        let text = String::from_utf8_lossy(&buf).to_string();
                        if let Some(h) = text.find("\r\n\r\n") {
                            let len = text[..h].lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                            if buf.len() >= h + 4 + len {
                                break serde_json::from_slice::<Value>(&buf[h + 4..h + 4 + len]).unwrap_or(Value::Null);
                            }
                        }
                    };
                    let path = String::from_utf8_lossy(&buf).split_whitespace().nth(1).unwrap_or("").to_string();
                    let n = {
                        let mut s = seen.lock().unwrap();
                        s.push(format!("{path} {}", body["status"].as_str().unwrap_or("")));
                        s.len()
                    };
                    on_put(n, &body);
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    let reply = json!({ "id": "r1", "updated": chrono::Utc::now().to_rfc3339() }).to_string();
                    let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).as_bytes()).await;
                });
            }
        });
        (url, puts)
    }

    #[tokio::test]
    async fn a_report_landing_during_the_upload_is_sent_at_once_and_never_replaced_by_the_echo() {
        let dir = std::env::temp_dir().join(format!("meetingly-cloud-{}-{}", std::process::id(), crate::chat::new_id()));
        let settings = Arc::new(SettingsStore::new(dir.join("settings.json"), Meta { version: "1".into(), platform: "win32".into(), locale: "en".into() }));
        let meetings = Arc::new(MeetingStore::new(dir.join("meetings.json")));
        meetings.save(Meeting { id: "long".into(), title: "long".into(), status: "processing".into(), full_transcript_text: "x".into(), ..Default::default() }, false);
        let cell: Arc<Mutex<Option<Arc<CloudSync>>>> = Arc::new(Mutex::new(None));
        let (m2, c2) = (meetings.clone(), cell.clone());
        let echo = |offset_ms: i64| json!({ "id": "r1", "localId": "long", "title": "long", "status": "processing", "transcript": [], "fullTranscriptText": "x", "summary": null, "created": chrono::Utc::now().to_rfc3339(), "updated": (chrono::Utc::now() + chrono::Duration::milliseconds(offset_ms)).to_rfc3339() });
        let (url, puts) = server(move |n, _| {
            if n == 1 {
                m2.update("long", false, |m| {
                    m.status = "completed".into();
                    m.summary = Some(json!({ "overview": "o" }));
                });
                if let Some(c) = c2.lock().unwrap().as_ref() {
                    c.import_meeting(&echo(1));
                }
            }
        })
        .await;
        settings.update(&json!({ "cloud": { "url": url, "token": "t", "userId": "u", "email": "a@b", "linkedAt": 1 } }), Origin::Cloud);
        let cloud = CloudSync::new(settings, meetings.clone(), "1".into(), Arc::new(|_| {}));
        *cell.lock().unwrap() = Some(cloud.clone());
        cloud.push_meetings().await;
        assert_eq!(*puts.lock().unwrap(), vec!["/api/app/meetings/long processing".to_string(), "/api/app/meetings/long completed".to_string()]);
        cloud.import_meeting(&json!({ "id": "r1", "localId": "long", "title": "long", "status": "processing", "transcript": [], "fullTranscriptText": "x", "summary": null, "created": chrono::Utc::now().to_rfc3339(), "updated": (chrono::Utc::now() + chrono::Duration::seconds(10)).to_rfc3339() }));
        let m = meetings.get("long").unwrap();
        assert_eq!((m.status.as_str(), m.remote_id.as_deref()), ("completed", Some("r1")));
        assert_eq!(m.summary.unwrap()["overview"], "o");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn urls_and_times() {
        assert_eq!(urlencode("1.3.3 beta"), "1.3.3%20beta");
        assert_eq!(cloud_url(None), "https://account.meetinglyai.com");
        assert_eq!(cloud_url(Some("http://127.0.0.1:8091/")), "http://127.0.0.1:8091");
        assert_eq!(parse_time("2026-12-04T13:17:00.000Z"), 1_796_390_220_000.0);
        assert_eq!(web_page("billing"), "/dashboard/plan");
    }
}

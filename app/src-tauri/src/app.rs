//! Startup wiring and the IPC surface (port of electron/main.ts and electron/ipc/index.ts): the services, the
//! renderer's invoke channels (shared/ipc.ts, unchanged), and the events pushed to the windows.

use crate::asr_model::{AsrModel, RefineModels, ASR_MODEL};
use crate::audio_capture::{self, AudioCapture};
use crate::chat::{ChatDeps, ChatService};
use crate::cloud::CloudSync;
use crate::i18n::{self, t, tv};
use crate::llm::Llm;
use crate::logger::{Level, Logger};
use crate::meetings::MeetingStore;
use crate::own_key::{OwnKeyInput, OwnKeyService};
use crate::plan::PlanService;
use crate::reports::ReportGenerator;
use crate::session::{RecordingSession, SessionDeps};
use crate::settings::{Meta, Origin, Settings, SettingsStore};
use crate::suggestions::SuggestionService;
use crate::transcript_files::TranscriptAutosave;
use crate::windows::{WindowManager, SUGGESTIONS_WIDTH};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_opener::OpenerExt;

pub struct App {
    pub handle: AppHandle,
    pub user_data: PathBuf,
    pub settings: Arc<SettingsStore>,
    pub meetings: Arc<MeetingStore>,
    pub chat: Arc<ChatService>,
    pub suggestions: Arc<SuggestionService>,
    pub session: Arc<RecordingSession>,
    pub cloud: Arc<CloudSync>,
    pub plan: Arc<PlanService>,
    pub own_key: Arc<OwnKeyService>,
    pub reports: Arc<ReportGenerator>,
    pub windows: Arc<WindowManager>,
    pub asr_model: Arc<AsrModel>,
    pub refine: Arc<RefineModels>,
    pub autosave: Arc<TranscriptAutosave>,
    audio: Mutex<Option<AudioCapture>>,
    last_transcript: Arc<Mutex<Option<PathBuf>>>,
    own_key_pending: AtomicBool,
    last_shortcuts: Mutex<String>,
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

/// <userData>: the same folder the Electron app used (%APPDATA%\Meetingly, ~/Library/Application Support/Meetingly,
/// ~/.config/Meetingly), so an existing install keeps its settings, meetings, account link and speech model.
pub fn user_data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("MEETINGLY_USER_DATA") {
        return PathBuf::from(dir);
    }
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("Meetingly")
}

const EDITABLE: [&str; 15] = [
    "outputLanguage", "audioLanguage", "audioSource", "transcriptionEngine", "audioDeviceId", "autoAnswer", "answerLength", "suggestions",
    "keepMeetingsLocal", "stealth", "autoLaunch", "hoverAnalyze", "prompts", "activePromptId", "shortcuts",
];

/// Account identity and credentials only change through their own flows (port of ipc/guard.ts).
fn renderer_settings_patch(input: &Value) -> Result<Value, String> {
    let obj = input.as_object().ok_or("Invalid settings update")?;
    let mut out = Map::new();
    for (k, v) in obj {
        if !EDITABLE.contains(&k.as_str()) {
            continue;
        }
        if ["autoLaunch", "stealth", "suggestions", "keepMeetingsLocal", "hoverAnalyze"].contains(&k.as_str()) && !v.is_boolean() {
            return Err(format!("Invalid {k}: expected a boolean"));
        }
        out.insert(k.clone(), v.clone());
    }
    Ok(Value::Object(out))
}

fn suggestions_visible(settings: &Settings, status: &str) -> bool {
    settings.suggestions && status != "idle"
}

impl App {
    /// Builds every service and wires them together. Runs inside Tauri's setup.
    pub fn start(handle: &AppHandle, bridge: String) -> Result<Arc<App>, String> {
        let user_data = user_data_dir();
        Logger::new(user_data.join("logs").join("meetingly.log"), Level::parse(&std::env::var("IGPT_LOG_LEVEL").unwrap_or_default())).install();
        let version = handle.package_info().version.to_string();
        crate::info!("app", "starting {version} {} (Rust)", platform());
        let locale = std::env::var("IGPT_SMOKE_LOCALE").ok().or_else(sys_locale::get_locale).unwrap_or_else(|| "en".into());
        let settings = Arc::new(SettingsStore::new(user_data.join("settings.json"), Meta { version, platform: platform().into(), locale }));
        i18n::set_locale(&settings.ui_locale());
        crate::secret_box::init(user_data.clone());
        crate::secret_box::seal_legacy(&settings);

        let llm = Arc::new(Llm::new(settings.clone()));
        let meetings = Arc::new(MeetingStore::new(user_data.join("meetings.json")));
        let reports = ReportGenerator::new(llm.clone(), meetings.clone(), settings.clone());
        let model_dir = std::env::var("MEETINGLY_MODEL_DIR").map(PathBuf::from).unwrap_or_else(|_| user_data.join("models"));
        let asr_model = AsrModel::new(model_dir.clone(), &ASR_MODEL);
        let refine = RefineModels::new(model_dir);
        let lib_dir = handle.path().resource_dir().map(|d| d.join("transcribe")).ok().filter(|d| d.join(if cfg!(windows) { "transcribe.dll" } else if cfg!(target_os = "macos") { "libtranscribe.dylib" } else { "libtranscribe.so" }).exists());
        crate::local_asr::set_native_lib_dir(lib_dir.unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("vendor").join("transcribe").join(dev_platform_dir())));

        // Each session is also a .txt in Documents/Meetingly.
        let transcripts = dirs::document_dir().unwrap_or_else(|| user_data.clone()).join("Meetingly");
        let autosave = TranscriptAutosave::new(transcripts);
        let windows = Arc::new(WindowManager::new(handle.clone(), bridge));
        handle.manage(windows.clone());

        let plan = PlanService::new(settings.clone());
        let last_transcript: Arc<Mutex<Option<PathBuf>>> = Arc::new(Mutex::new(None));
        let session = {
            let plan = plan.clone();
            let autosave_f = autosave.clone();
            let autosave_d = autosave.clone();
            let last = last_transcript.clone();
            RecordingSession::new(SessionDeps {
                settings: settings.clone(),
                meetings: meetings.clone(),
                reports: Some(reports.clone()),
                asr_model: Some(asr_model.clone()),
                refine: Some(refine.clone()),
                cloud_transcription: Arc::new(move || plan.plan_name().as_deref() == Some("unlimited")),
                on_finished: Some(Arc::new(move |m| match autosave_f.finish(m) {
                    Ok(path) => {
                        crate::info!("session", "transcript saved to {}", path.display());
                        *last.lock().unwrap() = Some(path);
                    }
                    Err(e) => crate::warn!("session", "could not save the transcript file: {e}"),
                })),
                on_discarded: Some(Arc::new(move || autosave_d.discard())),
                create_socket: None,
            })
        };
        {
            let s = session.clone();
            autosave.set_draft(Arc::new(move || s.draft()));
        }
        let chat = {
            let w1 = windows.clone();
            let w2 = windows.clone();
            let plan = plan.clone();
            ChatService::new(ChatDeps {
                settings: settings.clone(),
                llm: llm.clone(),
                session: session.clone(),
                capture: Arc::new(|| Box::pin(async { tokio::task::spawn_blocking(crate::screen_capture::capture_screen).await.map_err(|e| e.to_string())? })),
                hide_for_capture: Some(Arc::new(move || {
                    let visible = w1.hide_for_capture();
                    let w = w2.clone();
                    if !visible.is_empty() {
                        std::thread::sleep(Duration::from_millis(150));
                    }
                    Box::new(move || w.restore_after_capture(visible))
                })),
                can_auto_answer: Some(Arc::new(move || plan.auto_answer_allowed())),
            })
        };
        let suggestions = SuggestionService::new(settings.clone(), llm.clone(), session.clone(), chat.clone());
        let opener = handle.clone();
        let cloud = CloudSync::new(
            settings.clone(),
            meetings.clone(),
            handle.package_info().version.to_string(),
            Arc::new(move |url: String| {
                if std::env::var("IGPT_SMOKE").is_err() {
                    let _ = opener.opener().open_url(url, None::<&str>);
                }
            }),
        );
        let own_key = Arc::new(OwnKeyService::new(settings.clone()));

        let app = Arc::new(App {
            handle: handle.clone(),
            user_data,
            settings,
            meetings,
            chat,
            suggestions,
            session,
            cloud,
            plan,
            own_key,
            reports,
            windows,
            asr_model,
            refine,
            autosave,
            audio: Mutex::new(None),
            last_transcript: last_transcript.clone(),
            own_key_pending: AtomicBool::new(false),
            last_shortcuts: Mutex::new(String::new()),
        });
        app.wire_events();
        app.apply_settings();
        {
            let a = Arc::downgrade(&app);
            app.settings.on_change(move |_, _| {
                if let Some(a) = a.upgrade() {
                    a.apply_settings();
                    // A new meeting language applies at once, mid-session too.
                    a.session.sync_engine();
                    a.prefetch_refine();
                }
            });
        }
        app.background_start();
        Ok(app)
    }

    fn background_start(self: &Arc<Self>) {
        let smoke = std::env::var("IGPT_SMOKE").is_ok();
        // A meeting left mid-report by a crash or a quit would sit on "processing" forever.
        let reports = self.reports.clone();
        tauri::async_runtime::spawn(async move { reports.resume_unfinished().await });
        // Reconnect to the linked account, if any. Never blocks startup.
        let cloud = self.cloud.clone();
        tauri::async_runtime::spawn(async move { cloud.start().await });
        if !smoke {
            self.plan.start();
        }
        // While listening, the transcript so far is saved every minute.
        let autosave = self.autosave.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                if let Err(e) = autosave.save() {
                    crate::warn!("session", "could not save the transcript so far: {e}");
                }
            }
        });
        // Fetch the on-device speech model in the background so the first Listen does not wait for it.
        if self.settings.get().transcription_engine == "local" && !self.asr_model.is_ready() && !smoke {
            let me = self.clone();
            tauri::async_runtime::spawn(async move {
                let logged = Arc::new(Mutex::new(-10i32));
                let l = logged.clone();
                let id = me.asr_model.on_progress(move |p| {
                    let mut last = l.lock().unwrap();
                    if p as i32 >= *last + 10 {
                        *last = p as i32;
                        crate::info!("asr", "model download {p}%");
                    }
                });
                match me.asr_model.ensure().await {
                    Ok(_) => {
                        crate::info!("asr", "model ready");
                        me.prefetch_refine();
                    }
                    Err(e) => crate::warn!("asr", "model download failed: {e}"),
                }
                me.asr_model.off_progress(id);
            });
        } else {
            self.prefetch_refine();
        }
    }

    /// The meeting language's second-pass model comes after the live one, and again when the language changes.
    fn prefetch_refine(&self) {
        let s = self.settings.get();
        let on_device = s.transcription_engine == "local" || s.keep_meetings_local || self.plan.plan_name().as_deref() != Some("unlimited");
        if on_device && self.asr_model.is_ready() && std::env::var("IGPT_SMOKE").is_err() {
            self.refine.prefetch(&s.audio_language);
        }
    }

    fn apply_settings(self: &Arc<Self>) {
        let s = self.settings.get();
        i18n::set_locale(&self.settings.ui_locale());
        self.windows.set_stealth(s.stealth);
        if !cfg!(debug_assertions) {
            let auto = self.handle.autolaunch();
            let _ = if s.auto_launch { auto.enable() } else { auto.disable() };
        }
        let serialized = serde_json::to_string(&s.shortcuts).unwrap_or_default();
        let changed = {
            let mut last = self.last_shortcuts.lock().unwrap();
            let changed = *last != serialized;
            *last = serialized;
            changed
        };
        if changed {
            self.register_shortcuts();
        }
    }

    /// Global shortcuts from the settings; the ones another app owns are reported to the Settings tab.
    fn register_shortcuts(self: &Arc<Self>) {
        let gs = self.handle.global_shortcut();
        let _ = gs.unregister_all();
        let mut failed = vec![];
        for (action, accelerator) in self.settings.get().shortcuts {
            let accelerator = accelerator.trim().to_string();
            if accelerator.is_empty() {
                continue;
            }
            let me = Arc::downgrade(self);
            let act = action.clone();
            let ok = gs.on_shortcut(accelerator.as_str(), move |_app, _sc, event| {
                if event.state == ShortcutState::Pressed {
                    if let Some(me) = me.upgrade() {
                        me.run_shortcut(&act);
                    }
                }
            });
            if ok.is_err() {
                crate::warn!("shortcuts", "could not register {action} = {accelerator}");
                failed.push(action);
            }
        }
        self.settings.set_shortcut_conflicts(failed);
        self.windows.broadcast("settings:changed", self.settings.view());
    }

    fn run_shortcut(self: &Arc<Self>, action: &str) {
        let w = &self.windows;
        match action {
            "showToolbar" => w.center_main(),
            "toggleAll" => w.toggle_all(),
            "chat" => w.toggle_panel("answers"),
            "dashboard" => {
                let cloud = self.cloud.clone();
                tauri::async_runtime::spawn(async move { cloud.open_web("").await });
            }
            "screenshot" => {
                w.show_panel("answers", false);
                let chat = self.chat.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = chat.screenshot(None).await;
                });
            }
            "listen" => match self.session.status().as_str() {
                "idle" => {
                    w.show_panel("transcript", false);
                    let s = self.session.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = s.start().await;
                    });
                }
                "recording" => {
                    self.session.pause();
                }
                "paused" => {
                    self.session.resume();
                }
                _ => {}
            },
            "moveLeft" => w.move_main(-1.0, 0.0),
            "moveRight" => w.move_main(1.0, 0.0),
            "moveUp" => w.move_main(0.0, -1.0),
            "moveDown" => w.move_main(0.0, 1.0),
            _ => {}
        }
    }

    /// The panel is wider while the suggestions rail shows (during a session, setting on).
    fn fit_panel(&self) {
        let extra = if suggestions_visible(&self.settings.get(), &self.session.status()) { SUGGESTIONS_WIDTH } else { 0.0 };
        self.windows.set_panel_extra(extra);
    }

    /// Pushes events from the services to the windows (registerIpc's second half), and logs the lifecycle events that
    /// matter when diagnosing a session afterwards (main.ts instrument()).
    fn wire_events(self: &Arc<Self>) {
        let last_status = Mutex::new(String::new());
        self.session.events.on("state", move |s| {
            let status = s["status"].as_str().unwrap_or("").to_string();
            let mut last = last_status.lock().unwrap();
            if *last != status {
                crate::info!("session", "status {status} connected={} source={} notice={}", s["connected"], s["audioSource"], s["notice"]);
                *last = status;
            }
        });
        self.session.events.on("utterance", |u| crate::info!("session", "utterance {} chars from {}", u["text"].as_str().map_or(0, |t| t.chars().count()), u["channel"]));
        self.chat.events.on("message", |m| crate::info!("chat", "{}/{} {} chars", m["role"].as_str().unwrap_or(""), m["kind"].as_str().unwrap_or(""), m["text"].as_str().map_or(0, |t| t.chars().count())));
        self.settings.on_change(|s, _| crate::info!("settings", "changed source={} autoAnswer={} answerLength={} audioLanguage={} outputLanguage={} stealth={}", s.audio_source, s.auto_answer, s.answer_length, s.audio_language, s.output_language, s.stealth));
        let w = self.windows.clone();
        let me = Arc::downgrade(self);
        self.session.events.on("state", move |state| {
            let Some(a) = me.upgrade() else { return };
            a.fit_panel();
            if state["status"] == "idle" {
                a.suggestions.reset();
                a.chat.reset_heard();
                a.stop_audio();
            } else {
                a.windows.ensure("chat");
            }
            a.windows.broadcast("session:state", state.clone());
        });
        let w1 = w.clone();
        self.session.events.on("transcript", move |e| w1.broadcast("session:transcript", e.clone()));
        let me = Arc::downgrade(self);
        self.session.events.on("utterance", move |u| {
            let Some(a) = me.upgrade() else { return };
            a.windows.broadcast("session:utterance", u.clone());
            if let Ok(utterance) = serde_json::from_value(u.clone()) {
                tauri::async_runtime::spawn(a.chat.clone().auto_answer(utterance));
            }
            a.suggestions.on_utterance();
        });
        let w2 = w.clone();
        self.suggestions.events.on("state", move |s| w2.broadcast("suggestions:state", s.clone()));
        let w3 = w.clone();
        let plan = self.plan.clone();
        self.chat.events.on("message", move |m| {
            w3.broadcast("chat:message", m.clone());
            // Usage moves with every answer and every limit error.
            if m["role"] == "assistant" {
                plan.refresh_soon(Duration::from_secs(2));
            }
        });
        // A hands-free answer is useless if the panel is hidden; never un-hides the app on its own.
        let w4 = w.clone();
        self.chat.events.on("auto-answer", move |_| w4.show_panel("answers", true));
        let w5 = w.clone();
        self.chat.events.on("chunk", move |c| w5.send("chat", "chat:chunk", c.clone()));
        let w6 = w.clone();
        self.chat.events.on("busy", move |b| w6.broadcast("chat:busy", b.clone()));
        let w7 = w.clone();
        self.chat.events.on("cleared", move |_| w7.broadcast("chat:cleared", Value::Null));
        let handle = self.handle.clone();
        self.meetings.on_changed(move |_| {
            let _ = handle.emit("meetings:changed", Value::Null);
        });
        let w8 = w.clone();
        self.cloud.events.on("state", move |s| {
            crate::info!("cloud", "status {}", s["status"].as_str().unwrap_or(""));
            w8.broadcast("cloud:state", s.clone());
        });
        let w9 = w.clone();
        self.plan.events.on("state", move |s| w9.broadcast("plan:state", s.clone()));
        let w10 = w.clone();
        self.windows.events.on("state", move |s| w10.broadcast("windows:state", s.clone()));
        // Linking or unlinking, or an own key, changes the plan itself.
        let identity = |s: &Settings| format!("{}|{}", s.cloud.as_ref().map(|c| c.token.clone()).unwrap_or_default(), if s.own_key.is_some() { "own" } else { "" });
        let last_identity = Mutex::new(identity(&self.settings.get()));
        let me = Arc::downgrade(self);
        self.settings.on_change(move |s, _| {
            let Some(a) = me.upgrade() else { return };
            let id = identity(s);
            {
                let mut last = last_identity.lock().unwrap();
                if *last != id {
                    *last = id;
                    a.plan.refresh_soon(Duration::from_millis(500));
                }
            }
            a.fit_panel();
            // Turned on mid-session: start from what was said so far.
            if suggestions_visible(s, &a.session.status()) {
                a.suggestions.on_utterance();
            }
            a.windows.broadcast("settings:changed", a.settings.view());
            // Session state carries the audio source, so the capture restarts when it changes mid-session.
            a.windows.broadcast("session:state", a.session.state());
        });
    }

    pub fn create_tray(self: &Arc<Self>) -> tauri::Result<()> {
        let h = &self.handle;
        let item = |id: &str, label: &str| MenuItem::with_id(h, id, t(label), true, None::<&str>);
        let menu = Menu::with_items(
            h,
            &[
                &item("show", "Show toolbar")?,
                &item("toggle", "Show / hide all windows")?,
                &item("transcript", "Live transcript")?,
                &item("transcripts", "Open saved transcripts")?,
                &PredefinedMenuItem::separator(h)?,
                &item("web", "Open web dashboard")?,
                &item("guide", "Guide")?,
                &item("ownkey", "Use your own API key…")?,
                &item("logs", "Open the log folder")?,
                &PredefinedMenuItem::separator(h)?,
                &item("quit", "Quit Meetingly")?,
            ],
        )?;
        let key = self.settings.get().shortcuts.get("showToolbar").cloned().unwrap_or_default().replace("CommandOrControl", if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" });
        let me = Arc::downgrade(self);
        let icon = h.default_window_icon().cloned();
        let mut builder = TrayIconBuilder::with_id("main").menu(&menu).tooltip(tv("Meetingly ({key} shows the toolbar)", &[("key", key)])).on_menu_event(move |app, event| {
            let Some(a) = me.upgrade() else { return };
            match event.id().as_ref() {
                "show" => a.windows.center_main(),
                "toggle" => a.windows.toggle_all(),
                "transcript" => a.windows.show_panel("transcript", false),
                "transcripts" => {
                    let _ = std::fs::create_dir_all(&a.autosave.dir);
                    let _ = app.opener().open_path(a.autosave.dir.to_string_lossy(), None::<&str>);
                }
                "web" | "guide" => {
                    let cloud = a.cloud.clone();
                    let page = if event.id().as_ref() == "guide" { "guide" } else { "" };
                    tauri::async_runtime::spawn(async move { cloud.open_web(page).await });
                }
                "ownkey" => a.open_own_key_form(),
                "logs" => {
                    if let Some(f) = crate::logger::log_file() {
                        let _ = app.opener().reveal_item_in_dir(f);
                    }
                }
                "quit" => a.quit(),
                _ => {}
            }
        });
        if let Some(icon) = icon {
            builder = builder.icon(icon);
        }
        builder.build(h)?;
        Ok(())
    }

    /// The tray's "Use your own API key…": the panel on Answers with the own-key form open.
    fn open_own_key_form(&self) {
        self.own_key_pending.store(true, Ordering::SeqCst);
        self.windows.show_panel("answers", false);
        self.windows.send("chat", "ownkey:open", Value::Null);
    }

    /// Quitting mid-session saves it like Finish: the meeting and its .txt now, the report on the next start.
    pub fn quit(self: &Arc<Self>) {
        crate::info!("app", "quitting");
        self.windows.set_quitting();
        let _ = self.handle.global_shortcut().unregister_all();
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            me.stop_audio();
            if std::env::var("IGPT_SMOKE").is_ok() {
                me.session.cancel();
            } else {
                me.session.finish().await;
            }
            // A downloaded update goes in now; its installer restarts the app.
            crate::updater::install_pending();
            me.handle.exit(0);
        });
    }

    fn stop_audio(&self) {
        if let Some(c) = self.audio.lock().unwrap().take() {
            c.stop();
        }
    }

    /// The renderer's `window.api.invoke(channel, ...args)`.
    pub async fn invoke(self: &Arc<Self>, label: &str, channel: &str, args: Vec<Value>) -> Result<Value, String> {
        if let Some(kind) = WindowManager::kind_of(label) {
            self.windows.page_loaded(kind);
        }
        let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
        let s = |i: usize| arg(i).as_str().unwrap_or("").to_string();
        let ok = Ok(Value::Null);
        match channel {
            "settings:get" => Ok(self.settings.view()),
            "settings:update" => {
                let patch = renderer_settings_patch(&arg(0))?;
                self.settings.update(&patch, Origin::Local);
                Ok(self.settings.view())
            }
            "windows:state" => Ok(self.windows.state()),
            "windows:show" => {
                self.windows.show(&s(0), false);
                ok
            }
            "windows:hide" => {
                self.windows.hide(&s(0));
                ok
            }
            "windows:toggle" => Ok(json!(self.windows.toggle(&s(0)))),
            "windows:toggle-all" => {
                self.windows.toggle_all();
                ok
            }
            "panel:show" => {
                let background = arg(1).get("background").and_then(Value::as_bool).unwrap_or(false);
                self.windows.show_panel(&s(0), background);
                ok
            }
            "panel:toggle" => {
                self.windows.toggle_panel(&s(0));
                ok
            }
            "panel:set-tab" => {
                self.windows.set_panel_tab(&s(0));
                ok
            }
            "windows:fit" => {
                if let Some(kind) = WindowManager::kind_of(label) {
                    let v = arg(0);
                    self.windows.fit(kind, v["width"].as_f64().unwrap_or(0.0), v["height"].as_f64().unwrap_or(0.0));
                }
                ok
            }
            "windows:drag" => {
                let v = arg(0);
                let fine = |n: &Value| n.as_f64().map_or(false, |x| x.is_finite() && x.abs() < 20_000.0);
                let phase = v["phase"].as_str().unwrap_or("");
                if ["start", "move", "end"].contains(&phase) && fine(&v["dx"]) && fine(&v["dy"]) {
                    self.windows.drag_main(phase, v["dx"].as_f64().unwrap(), v["dy"].as_f64().unwrap());
                }
                ok
            }
            "transcripts:reveal" => {
                let last = self.last_transcript.lock().unwrap().clone();
                match last.filter(|p| p.exists()) {
                    Some(p) => {
                        let _ = self.handle.opener().reveal_item_in_dir(p);
                    }
                    None => {
                        let _ = std::fs::create_dir_all(&self.autosave.dir);
                        let _ = self.handle.opener().open_path(self.autosave.dir.to_string_lossy(), None::<&str>);
                    }
                }
                ok
            }
            "app:quit" => {
                self.quit();
                ok
            }
            "app:open-logs" => {
                if let Some(f) = crate::logger::log_file() {
                    let _ = self.handle.opener().reveal_item_in_dir(f);
                }
                ok
            }
            "app:log" => {
                let e = arg(0);
                let level = Level::parse(e["level"].as_str().unwrap_or("info"));
                crate::logger::log(level, &format!("ui:{}", e["scope"].as_str().unwrap_or("")), e["message"].as_str().unwrap_or(""), e.get("data"));
                ok
            }
            "session:state" => Ok(self.session.state()),
            "session:start" => self.session.start().await,
            "session:pause" => Ok(self.session.pause()),
            "session:resume" => Ok(self.session.resume()),
            "session:finish" => Ok(serde_json::to_value(self.session.finish().await).unwrap_or(Value::Null)),
            "session:cancel" => Ok(self.session.cancel()),
            "session:audio" => ok, // the Rust app captures audio itself (audio:start)
            "session:transcript" => Ok(json!(self.session.transcript())),
            "session:last-utterance" => Ok(serde_json::to_value(self.session.last()).unwrap_or(Value::Null)),
            "audio:start" => {
                let v = arg(0);
                self.stop_audio();
                // Smoke runs feed a speech file instead: never the real microphone or system sound.
                if std::env::var("IGPT_SMOKE").is_ok() {
                    return Ok(json!({ "warnings": [] }));
                }
                let session = self.session.clone();
                let handle = self.handle.clone();
                let target = label.to_string();
                let capture = audio_capture::start(
                    v["source"].as_str().unwrap_or("both"),
                    v["deviceId"].as_str().unwrap_or(""),
                    Arc::new(move |pcm| session.send_audio(&pcm)),
                    Arc::new(move |mic, sys| {
                        let _ = handle.emit_to(target.as_str(), "audio:levels", json!({ "microphone": mic, "system": sys }));
                    }),
                )?;
                let warnings = capture.warnings.clone();
                *self.audio.lock().unwrap() = Some(capture);
                Ok(json!({ "warnings": warnings }))
            }
            "audio:stop" => {
                self.stop_audio();
                ok
            }
            "audio:devices" => Ok(serde_json::to_value(audio_capture::list_inputs()).unwrap_or(json!([]))),
            "chat:history" => Ok(serde_json::to_value(self.chat.history()).unwrap_or(json!([]))),
            "chat:send" => {
                // Fire and forget: the reply streams back through events.
                tauri::async_runtime::spawn(self.chat.clone().send(s(0), None));
                ok
            }
            "chat:answer-last" => Ok(json!(self.chat.clone().answer_last().await)),
            "chat:clear" => {
                self.chat.clear();
                ok
            }
            "chat:screenshot" => self.chat.clone().screenshot(arg(0).as_str().map(String::from)).await,
            "suggestions:state" => Ok(self.suggestions.state()),
            "suggestions:refresh" => {
                tauri::async_runtime::spawn(self.suggestions.clone().refresh());
                ok
            }
            "suggestions:use" => {
                // The answer lands in the Answers tab: show it, even when the transcript tab was open.
                if self.suggestions.use_item(&s(0)) {
                    self.windows.show_panel("answers", false);
                }
                ok
            }
            "cloud:state" => Ok(self.cloud.state()),
            "cloud:link-start" => self.cloud.link_start().await,
            "cloud:link-cancel" => Ok(self.cloud.link_cancel()),
            "cloud:unlink" => Ok(self.cloud.unlink().await),
            "cloud:open-web" => {
                self.cloud.open_web(&s(0)).await;
                ok
            }
            "cloud:sync-now" => Ok(self.cloud.sync_now().await),
            "plan:state" => Ok(self.plan.state()),
            "plan:refresh" => Ok(self.plan.refresh().await),
            "plan:upgrade" => {
                self.cloud.open_web("billing").await;
                ok
            }
            "ownkey:models" => {
                let input: OwnKeyInput = serde_json::from_value(arg(0)).map_err(|e| e.to_string())?;
                Ok(json!(self.own_key.models(input).await?))
            }
            "ownkey:save" => {
                let input: OwnKeyInput = serde_json::from_value(arg(0)).map_err(|e| e.to_string())?;
                self.own_key.save(input).await?;
                Ok(self.settings.view())
            }
            "ownkey:clear" => {
                self.own_key.clear();
                Ok(self.settings.view())
            }
            "ownkey:pending" => Ok(json!(self.own_key_pending.swap(false, Ordering::SeqCst))),
            other => Err(format!("Unknown IPC channel: {other}")),
        }
    }
}

fn dev_platform_dir() -> String {
    let os = if cfg!(windows) { "win" } else if cfg!(target_os = "macos") { "mac" } else { "linux" };
    let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
    format!("{os}-{arch}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_renderer_cannot_change_identity_or_credentials() {
        let patch = renderer_settings_patch(&json!({ "answerLength": "short", "cloud": { "token": "x" }, "ownKey": {}, "deviceId": "abc" })).unwrap();
        assert_eq!(patch, json!({ "answerLength": "short" }));
        assert!(renderer_settings_patch(&json!({ "stealth": "yes" })).is_err());
        assert_eq!(renderer_settings_patch(&json!({ "hoverAnalyze": true })).unwrap(), json!({ "hoverAnalyze": true }));
        assert!(renderer_settings_patch(&json!({ "hoverAnalyze": "yes" })).is_err());
        assert!(renderer_settings_patch(&json!([1])).is_err());
    }
}

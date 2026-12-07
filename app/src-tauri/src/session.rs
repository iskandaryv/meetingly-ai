//! The one recording session (port of electron/services/session.ts): owns the transcript, the transcription engine,
//! reconnection and utterance detection. Events: "state", "transcript" (TranscriptEvent), "utterance" (Utterance).

use crate::asr_model::{AsrModel, RefineModels};
use crate::chat::{SessionView, Utterance};
use crate::deepgram::DeepgramSocket;
use crate::events::Events;
use crate::i18n::{t, tv};
use crate::llm::relay_identity;
use crate::local_asr::LocalAsrSocket;
use crate::meetings::{now_ms, Meeting, MeetingStore, Segment};
use crate::reports::ReportGenerator;
use crate::settings::SettingsStore;
use crate::suggestions::TranscriptSource;
use crate::transcription::{SocketEvent, SocketSink, TranscriptEvent, TranscriptionSocket};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

const MAX_RECONNECTS: u32 = 5;
/// An utterance is also closed when the speaker keeps talking this long without a pause.
const UTTERANCE_MAX_MS: f64 = 20_000.0;

pub type CreateSocket = Arc<dyn Fn(String, String, SocketSink) -> Arc<dyn TranscriptionSocket> + Send + Sync>;

pub struct SessionDeps {
    pub settings: Arc<SettingsStore>,
    pub meetings: Arc<MeetingStore>,
    pub reports: Option<Arc<ReportGenerator>>,
    /// The on-device model; without it the session always uses the cloud.
    pub asr_model: Option<Arc<AsrModel>>,
    pub refine: Option<Arc<RefineModels>>,
    /// Whether the plan includes cloud transcription (Unlimited); otherwise the setting is ignored.
    pub cloud_transcription: Arc<dyn Fn() -> bool + Send + Sync>,
    pub on_finished: Option<Arc<dyn Fn(&Meeting) + Send + Sync>>,
    pub on_discarded: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Injectable for tests.
    pub create_socket: Option<CreateSocket>,
}

#[derive(Default)]
struct State {
    status: String,
    started_at: Option<f64>,
    notice: Option<String>,
    socket: Option<Arc<dyn TranscriptionSocket>>,
    /// Bumped for every engine opened: events from an older one are ignored.
    generation: u64,
    reconnects: u32,
    reconnect_pending: bool,
    segments: Vec<Segment>,
    pending: HashMap<String, Vec<Segment>>,
    last_utterance: Option<Utterance>,
    engine_key: String,
    opening: bool,
}

pub struct RecordingSession {
    deps: SessionDeps,
    state: Mutex<State>,
    me: Mutex<Weak<RecordingSession>>,
    pub events: Events,
}

/// Join segments, prefixing a speaker label (You / Them, or the diarized speaker) whenever it changes.
pub fn format_transcript(segments: &[Segment]) -> String {
    let labelled = segments.iter().any(|s| s.channel.is_some() || s.speaker.is_some());
    if !labelled {
        return segments.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ");
    }
    let mut lines: Vec<String> = vec![];
    let mut current: Option<String> = None;
    for s in segments {
        let label = match (&s.channel, s.speaker) {
            (Some(c), _) if c == "you" => "You".to_string(),
            (Some(c), _) if c == "them" => "Them".to_string(),
            (_, Some(n)) => format!("Speaker {}", n + 1),
            _ => "Unknown".to_string(),
        };
        if current.as_ref() != Some(&label) {
            lines.push(format!("{label}: {}", s.text));
            current = Some(label);
        } else if let Some(last) = lines.last_mut() {
            last.push(' ');
            last.push_str(&s.text);
        }
    }
    lines.join("\n")
}

/// Stereo PCM16 (interleaved) to mono by averaging, for engines that take one stream (Deepgram).
pub fn downmix(stereo: &[u8]) -> Vec<u8> {
    stereo
        .chunks_exact(4)
        .flat_map(|f| {
            let l = i16::from_le_bytes([f[0], f[1]]) as i32;
            let r = i16::from_le_bytes([f[2], f[3]]) as i32;
            (((l + r) >> 1) as i16).to_le_bytes()
        })
        .collect()
}

pub fn title_from_transcript(text: &str) -> String {
    let clean = text.trim();
    if clean.is_empty() {
        return t("Untitled meeting");
    }
    let first = clean.split(['.', '!', '?']).next().unwrap_or("").trim();
    let n = first.chars().count();
    if (6..=60).contains(&n) {
        return first.to_string();
    }
    if clean.chars().count() > 60 {
        format!("{}…", clean.chars().take(57).collect::<String>().trim_end())
    } else {
        clean.to_string()
    }
}

impl RecordingSession {
    pub fn new(deps: SessionDeps) -> Arc<RecordingSession> {
        let s = Arc::new(RecordingSession { deps, state: Mutex::new(State { status: "idle".into(), ..Default::default() }), me: Mutex::new(Weak::new()), events: Events::default() });
        *s.me.lock().unwrap() = Arc::downgrade(&s);
        s
    }

    fn arc(&self) -> Option<Arc<RecordingSession>> {
        self.me.lock().unwrap().upgrade()
    }

    pub fn status(&self) -> String {
        self.state.lock().unwrap().status.clone()
    }

    pub fn state(&self) -> Value {
        let s = self.deps.settings.get();
        let st = self.state.lock().unwrap();
        json!({
            "status": st.status, "startedAt": st.started_at, "notice": st.notice,
            "connected": st.socket.as_ref().map_or(false, |x| x.is_open()),
            "audioSource": s.audio_source, "audioDeviceId": s.audio_device_id
        })
    }

    pub fn transcript(&self) -> String {
        format_transcript(&self.state.lock().unwrap().segments)
    }

    pub fn last(&self) -> Option<Utterance> {
        self.state.lock().unwrap().last_utterance.clone()
    }

    pub async fn start(&self) -> Result<Value, String> {
        {
            let mut st = self.state.lock().unwrap();
            if st.status != "idle" {
                drop(st);
                return Ok(self.state());
            }
            st.segments.clear();
            st.pending.clear();
            st.last_utterance = None;
            st.reconnects = 0;
            st.started_at = Some(now_ms());
        }
        self.set_status("connecting", None);
        match self.open_socket().await {
            Ok(()) => {
                self.set_status("recording", None);
                // The meeting language may have changed while the engine started (the model downloads on first use).
                self.sync_engine();
                Ok(self.state())
            }
            Err(e) => {
                {
                    let mut st = self.state.lock().unwrap();
                    st.socket = None;
                    st.started_at = None;
                }
                self.set_status("idle", Some(e.clone()));
                Err(e)
            }
        }
    }

    pub fn pause(&self) -> Value {
        if self.status() == "recording" {
            self.set_status("paused", None);
        }
        self.state()
    }

    pub fn resume(&self) -> Value {
        if self.status() != "paused" {
            return self.state();
        }
        let open = self.state.lock().unwrap().socket.as_ref().map_or(false, |s| s.is_open());
        if open {
            self.set_status("recording", None);
        } else {
            self.set_status("connecting", None);
            if let Some(me) = self.arc() {
                tokio::spawn(async move {
                    match me.open_socket().await {
                        Ok(()) => {
                            me.set_status("recording", None);
                            me.sync_engine();
                        }
                        Err(e) => me.set_status("idle", Some(e)),
                    }
                });
            }
        }
        self.state()
    }

    /// Capture delivers 16 kHz stereo PCM16: left = microphone (you), right = system audio (them).
    pub fn send_audio(&self, pcm16: &[u8]) {
        let socket = {
            let st = self.state.lock().unwrap();
            if st.status != "recording" {
                return;
            }
            st.socket.clone()
        };
        if let Some(s) = socket {
            if s.stereo() {
                s.send_audio(pcm16);
            } else {
                s.send_audio(&downmix(pcm16));
            }
        }
    }

    /// Stop and save. None when nothing was transcribed.
    pub async fn finish(&self) -> Option<Meeting> {
        if self.status() == "idle" {
            return None;
        }
        let socket = self.state.lock().unwrap().socket.clone();
        if let Some(s) = socket {
            s.flush();
        }
        let meeting = self.to_meeting(now_ms());
        self.teardown();
        self.set_status("idle", None);
        let meeting = meeting?;
        // Kept on this computer: no report (it would send the transcript to the AI) and never synced.
        let local = self.deps.settings.get().keep_meetings_local;
        let mut saved = meeting;
        if local {
            saved.status = "completed".into();
            saved.local_only = Some(true);
        }
        self.deps.meetings.save(saved.clone(), false);
        if let Some(f) = &self.deps.on_finished {
            f(&saved);
        }
        // The report runs in the background; the meeting syncs to the dashboard when it's done.
        if !local {
            if let Some(reports) = self.deps.reports.clone() {
                let id = saved.id.clone();
                tokio::spawn(async move {
                    reports.generate(&id).await;
                });
            }
        }
        Some(saved)
    }

    /// The session so far, saved nowhere (the transcript file is written from it every minute).
    pub fn draft(&self) -> Option<Meeting> {
        if self.status() == "idle" {
            None
        } else {
            self.to_meeting(now_ms())
        }
    }

    pub fn cancel(&self) -> Value {
        let active = self.status() != "idle";
        self.teardown();
        {
            let mut st = self.state.lock().unwrap();
            st.segments.clear();
            st.pending.clear();
        }
        self.set_status("idle", None);
        if active {
            if let Some(f) = &self.deps.on_discarded {
                f();
            }
        }
        self.state()
    }

    /// Settings changed: when the meeting language (or the engine) differs from the running engine's, it reopens.
    pub fn sync_engine(&self) {
        {
            let st = self.state.lock().unwrap();
            if st.status != "recording" && st.status != "paused" {
                return;
            }
            if st.opening || st.reconnect_pending || self.engine_choice().2 == st.engine_key {
                return;
            }
        }
        // Words heard in the old language don't start an utterance together with the new ones.
        self.state.lock().unwrap().pending.clear();
        let Some(me) = self.arc() else { return };
        tokio::spawn(async move {
            let generation_before = me.state.lock().unwrap().generation;
            match me.open_socket().await {
                Ok(()) => me.sync_engine(),
                Err(e) => {
                    let st = me.state.lock().unwrap();
                    // Stopped, or replaced by another start in the meantime: nothing to recover.
                    if st.status == "idle" || st.generation != generation_before + 1 {
                        return;
                    }
                    drop(st);
                    crate::warn!("session", "could not switch the speech engine: {e}");
                    me.schedule_reconnect();
                }
            }
        });
    }

    fn to_meeting(&self, end: f64) -> Option<Meeting> {
        let st = self.state.lock().unwrap();
        if st.segments.is_empty() {
            return None;
        }
        let start = st.started_at.unwrap_or(end);
        let segments = st.segments.clone();
        let text = segments.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ");
        Some(Meeting {
            id: format!("meeting_{}_{}", start as u64, &crate::chat::new_id()[..6].to_lowercase()),
            title: title_from_transcript(&text),
            start_time: start,
            end_time: end,
            duration: end - start,
            full_transcript_text: format_transcript(&segments),
            transcript: segments,
            language: self.deps.settings.get().audio_language,
            status: "processing".into(),
            created_at: end,
            updated_at: end,
            ..Default::default()
        })
    }

    /// The engine and meeting language the settings ask for now: (asr locale or deepgram code, local, key).
    fn engine_choice(&self) -> (String, bool, String) {
        let s = self.deps.settings.get();
        let language = crate::shared::language(&s.audio_language);
        // Cloud transcription is part of Unlimited; on any other plan (or with only an own key) it stays here.
        let cloud_allowed = (self.deps.cloud_transcription)() && !(s.own_key.is_some() && s.cloud.is_none());
        let local = self.deps.asr_model.is_some() && (s.transcription_engine == "local" || !cloud_allowed || s.keep_meetings_local);
        let key = format!("{}:{}", language.code, if local { "local" } else { "cloud" });
        (if local { language.asr.clone() } else { language.deepgram.clone() }, local, key)
    }

    async fn open_socket(&self) -> Result<(), String> {
        let Some(me) = self.arc() else { return Err("gone".into()) };
        let (language, local, key) = self.engine_choice();
        let code = crate::shared::language(&self.deps.settings.get().audio_language).code.clone();
        let generation = {
            let mut st = self.state.lock().unwrap();
            if let Some(old) = st.socket.take() {
                old.close();
            }
            st.generation += 1;
            st.generation
        };
        let weak = Arc::downgrade(&me);
        let sink: SocketSink = Arc::new(move |event| {
            if let Some(me) = weak.upgrade() {
                me.on_socket_event(generation, event);
            }
        });
        let socket: Arc<dyn TranscriptionSocket> = match &self.deps.create_socket {
            Some(create) => create(self.deps.settings.device_id(), language, sink),
            None if local => Arc::new(LocalAsrSocket::new(language, self.deps.asr_model.clone().unwrap(), self.deps.refine.as_ref().and_then(|r| r.for_language(&code)), sink)),
            None => Arc::new(DeepgramSocket::new(self.deps.settings.device_id(), language, relay_identity(&self.deps.settings), sink)),
        };
        {
            let mut st = self.state.lock().unwrap();
            st.socket = Some(socket.clone());
            st.engine_key = key;
            st.opening = true;
        }
        let result = socket.connect().await;
        {
            let mut st = self.state.lock().unwrap();
            if st.generation == generation {
                st.opening = false;
            }
        }
        result?;
        {
            let mut st = self.state.lock().unwrap();
            st.reconnects = 0;
            st.notice = None;
        }
        self.emit_state();
        Ok(())
    }

    fn on_socket_event(&self, generation: u64, event: SocketEvent) {
        if self.state.lock().unwrap().generation != generation {
            return;
        }
        match event {
            SocketEvent::Transcript(e) => self.on_transcript(e),
            SocketEvent::Error(e) => crate::warn!("asr", "{e}"),
            SocketEvent::Progress(p) => {
                self.state.lock().unwrap().notice = Some(tv("Downloading the speech model, {percent}%. This happens once.", &[("percent", p.to_string())]));
                self.emit_state();
            }
            SocketEvent::Close { by_us, .. } => {
                if by_us || self.status() == "idle" {
                    return;
                }
                self.emit_state();
                self.schedule_reconnect();
            }
        }
    }

    fn schedule_reconnect(&self) {
        let delay = {
            let mut st = self.state.lock().unwrap();
            if st.reconnect_pending {
                return;
            }
            if st.reconnects >= MAX_RECONNECTS {
                drop(st);
                return self.set_status("paused", Some(t("Connection lost. Press resume to reconnect.")));
            }
            st.reconnects += 1;
            st.reconnect_pending = true;
            st.notice = Some(tv("Connection lost, reconnecting ({n}/{max})…", &[("n", st.reconnects.to_string()), ("max", MAX_RECONNECTS.to_string())]));
            Duration::from_millis((1000u64 << (st.reconnects - 1)).min(30_000))
        };
        self.emit_state();
        let Some(me) = self.arc() else { return };
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            me.state.lock().unwrap().reconnect_pending = false;
            if me.status() == "idle" {
                return;
            }
            match me.open_socket().await {
                Ok(()) => me.sync_engine(),
                Err(e) => {
                    crate::warn!("session", "reconnect failed: {e}");
                    me.schedule_reconnect();
                }
            }
        });
    }

    fn on_transcript(&self, event: TranscriptEvent) {
        self.events.emit("transcript", &serde_json::to_value(&event).unwrap_or_default());
        if !event.is_final {
            return;
        }
        let segment = Segment { text: event.text.clone(), timestamp: now_ms(), confidence: event.confidence, speaker: event.speaker, channel: event.channel.clone() };
        let key = segment.channel.clone().unwrap_or_else(|| "all".into());
        let close = {
            let mut st = self.state.lock().unwrap();
            st.segments.push(segment.clone());
            let pending = st.pending.entry(key.clone()).or_default();
            pending.push(segment);
            event.speech_final || now_ms() - pending[0].timestamp > UTTERANCE_MAX_MS
        };
        if close {
            self.close_utterance(&key);
        }
    }

    fn close_utterance(&self, key: &str) {
        let utterance = {
            let mut st = self.state.lock().unwrap();
            let Some(pending) = st.pending.remove(key).filter(|p| !p.is_empty()) else { return };
            let last = pending.last().unwrap();
            let u = Utterance { text: pending.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" "), speaker: last.speaker, channel: last.channel.clone(), timestamp: now_ms() };
            st.last_utterance = Some(u.clone());
            u
        };
        self.events.emit("utterance", &serde_json::to_value(&utterance).unwrap_or_default());
    }

    fn teardown(&self) {
        let socket = {
            let mut st = self.state.lock().unwrap();
            st.generation += 1;
            st.reconnect_pending = false;
            st.started_at = None;
            st.notice = None;
            st.socket.take()
        };
        if let Some(s) = socket {
            s.close();
        }
    }

    fn set_status(&self, status: &str, notice: Option<String>) {
        {
            let mut st = self.state.lock().unwrap();
            st.status = status.into();
            st.notice = notice;
        }
        self.emit_state();
    }

    fn emit_state(&self) {
        self.events.emit("state", &self.state());
    }
}

impl SessionView for RecordingSession {
    fn transcript_text(&self) -> String {
        self.transcript()
    }
    fn last_utterance(&self) -> Option<Utterance> {
        self.last()
    }
}

impl TranscriptSource for RecordingSession {
    fn transcript_text(&self) -> String {
        self.transcript()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Meta;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct FakeSocket {
        sink: SocketSink,
        open: AtomicBool,
        audio: Mutex<usize>,
    }

    #[async_trait::async_trait]
    impl TranscriptionSocket for FakeSocket {
        fn is_open(&self) -> bool {
            self.open.load(Ordering::SeqCst)
        }
        fn stereo(&self) -> bool {
            true
        }
        async fn connect(&self) -> Result<(), String> {
            self.open.store(true, Ordering::SeqCst);
            Ok(())
        }
        fn send_audio(&self, pcm16: &[u8]) {
            *self.audio.lock().unwrap() += pcm16.len();
        }
        fn close(&self) {
            self.open.store(false, Ordering::SeqCst);
        }
    }

    fn setup() -> (Arc<RecordingSession>, Arc<Mutex<Option<Arc<FakeSocket>>>>, Arc<MeetingStore>) {
        let dir = std::env::temp_dir().join(format!("meetingly-session-{}-{}", std::process::id(), crate::chat::new_id()));
        let settings = Arc::new(SettingsStore::new(dir.join("settings.json"), Meta { version: "1".into(), platform: "win32".into(), locale: "en".into() }));
        let meetings = Arc::new(MeetingStore::new(dir.join("meetings.json")));
        let last: Arc<Mutex<Option<Arc<FakeSocket>>>> = Arc::new(Mutex::new(None));
        let l = last.clone();
        let session = RecordingSession::new(SessionDeps {
            settings,
            meetings: meetings.clone(),
            reports: None,
            asr_model: None,
            refine: None,
            cloud_transcription: Arc::new(|| true),
            on_finished: None,
            on_discarded: None,
            create_socket: Some(Arc::new(move |_d, _l, sink| {
                let s = Arc::new(FakeSocket { sink, open: AtomicBool::new(false), audio: Mutex::new(0) });
                *l.lock().unwrap() = Some(s.clone());
                s as Arc<dyn TranscriptionSocket>
            })),
        });
        (session, last, meetings)
    }

    fn said(socket: &FakeSocket, text: &str, channel: &str, speech_final: bool) {
        (socket.sink)(SocketEvent::Transcript(TranscriptEvent { text: text.into(), is_final: true, speech_final, confidence: 1.0, speaker: None, channel: Some(channel.into()) }));
    }

    #[tokio::test]
    async fn utterances_close_per_channel_and_finish_saves_the_meeting() {
        let (session, socket, meetings) = setup();
        let heard = Arc::new(Mutex::new(vec![]));
        let h = heard.clone();
        session.events.on("utterance", move |u| h.lock().unwrap().push(u["text"].as_str().unwrap().to_string()));
        session.start().await.unwrap();
        assert_eq!(session.status(), "recording");
        let s = socket.lock().unwrap().clone().unwrap();
        said(&s, "So how would you design", "them", false);
        said(&s, "Hm", "you", true);
        said(&s, "a rate limiter?", "them", true);
        assert_eq!(*heard.lock().unwrap(), vec!["Hm".to_string(), "So how would you design a rate limiter?".to_string()]);
        assert_eq!(session.last().unwrap().channel.as_deref(), Some("them"));
        assert_eq!(session.transcript(), "Them: So how would you design\nYou: Hm\nThem: a rate limiter?");
        session.send_audio(&[0u8; 8]);
        assert_eq!(*s.audio.lock().unwrap(), 8);
        let m = session.finish().await.unwrap();
        assert_eq!(m.title, "So how would you design Hm a rate limiter");
        assert_eq!(meetings.list().len(), 1);
        assert_eq!(session.status(), "idle");
        assert!(!s.is_open());
    }

    #[tokio::test]
    async fn an_engine_that_closes_on_its_own_is_reconnected() {
        let (session, socket, _m) = setup();
        session.start().await.unwrap();
        let first = socket.lock().unwrap().clone().unwrap();
        (first.sink)(SocketEvent::Close { code: 1006, reason: "gone".into(), by_us: false });
        assert!(session.state()["notice"].as_str().unwrap().contains("reconnecting (1/5)"));
        tokio::time::sleep(Duration::from_millis(1200)).await;
        let second = socket.lock().unwrap().clone().unwrap();
        assert!(!Arc::ptr_eq(&first, &second) && second.is_open());
        assert_eq!(session.state()["notice"], Value::Null);
    }

    #[test]
    fn titles_and_downmix() {
        assert_eq!(title_from_transcript("Hi. Let's talk about the roadmap for Q3"), "Let's talk about the roadmap for Q3".chars().take(0).collect::<String>() + "Hi. Let's talk about the roadmap for Q3");
        assert_eq!(title_from_transcript("Weekly sync with the data team. Then more"), "Weekly sync with the data team");
        assert_eq!(downmix(&[0x10, 0x00, 0x30, 0x00]), vec![0x20, 0x00]);
    }
}

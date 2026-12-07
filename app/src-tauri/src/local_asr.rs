//! On-device transcription (port of electron/services/localAsr.ts): the speech worker process (asr/mod.rs) for the
//! live model, and with a second-pass model another worker that writes each finished utterance again before it goes
//! out as final (the live words stay the streaming model's). If that is slow or fails, the live text goes out.

use crate::asr::{refine_payload, write_frame, FRAME_AUDIO, FRAME_REFINE, FRAME_START, FRAME_START_REFINE, FRAME_STOP};
use crate::asr_model::{AsrModel, RefineOptions};
use crate::i18n::{t, tv};
use crate::refine_queue::{FinalText, RefineQueue};
use crate::transcription::{SocketEvent, SocketSink, TranscriptEvent, TranscriptionSocket};
use base64::Engine as _;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const READY_TIMEOUT: Duration = Duration::from_secs(60);

static LIB_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Where transcribe.cpp lives: bundled resources in an installed app, vendor/transcribe/<platform> in development.
pub fn set_native_lib_dir(dir: PathBuf) {
    let _ = LIB_DIR.set(dir);
}

pub fn native_lib_dir() -> PathBuf {
    LIB_DIR.get().cloned().unwrap_or_else(|| PathBuf::from("vendor/transcribe"))
}

/// A worker process: frames go to it through a writer thread, so audio capture never waits on the pipe.
struct Worker {
    tx: mpsc::Sender<(u8, Vec<u8>)>,
    child: Arc<Mutex<Child>>,
}

impl Worker {
    fn spawn(name: &str, on_line: impl Fn(Value) + Send + 'static, on_exit: impl FnOnce(i32) + Send + 'static) -> Result<Worker, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut cmd = Command::new(exe);
        cmd.arg("--asr-worker").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().map_err(|e| format!("{name}: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let child = Arc::new(Mutex::new(child));
        let (tx, rx) = mpsc::channel::<(u8, Vec<u8>)>();
        std::thread::spawn(move || {
            for (kind, payload) in rx {
                if write_frame(&mut stdin, kind, &payload).is_err() {
                    break;
                }
            }
        });
        let waiter = child.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    on_line(v);
                }
            }
            let code = waiter.lock().unwrap().wait().ok().and_then(|s| s.code()).unwrap_or(-1);
            on_exit(code);
        });
        Ok(Worker { tx, child })
    }

    fn send(&self, kind: u8, payload: Vec<u8>) {
        let _ = self.tx.send((kind, payload));
    }

    /// Asks it to stop (it flushes the last utterance and exits), and kills it if it hangs.
    fn stop(&self) {
        self.send(FRAME_STOP, vec![]);
        let child = self.child.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            let _ = child.lock().unwrap().kill();
        });
    }
}

pub struct LocalAsrSocket {
    language: String,
    model: Arc<AsrModel>,
    refine: Option<RefineOptions>,
    sink: SocketSink,
    child: Mutex<Option<Worker>>,
    refiner: Mutex<Option<Worker>>,
    refiner_ready: Arc<AtomicBool>,
    ready: Arc<AtomicBool>,
    closed_by_us: Arc<AtomicBool>,
    live: Mutex<HashMap<u8, String>>,
    queue: OnceLock<Arc<RefineQueue>>,
    utterances: Mutex<(u64, u64, u64)>,
}

fn channel_name(c: u8) -> String {
    if c == 0 { "you".into() } else { "them".into() }
}

impl LocalAsrSocket {
    pub fn new(language: String, model: Arc<AsrModel>, refine: Option<RefineOptions>, sink: SocketSink) -> Arc<LocalAsrSocket> {
        let me = Arc::new(LocalAsrSocket {
            language,
            model,
            refine,
            sink,
            child: Mutex::new(None),
            refiner: Mutex::new(None),
            refiner_ready: Arc::new(AtomicBool::new(false)),
            ready: Arc::new(AtomicBool::new(false)),
            closed_by_us: Arc::new(AtomicBool::new(false)),
            live: Mutex::new(HashMap::new()),
            queue: OnceLock::new(),
            utterances: Mutex::new((0, 0, 0)),
        });
        let weak = Arc::downgrade(&me);
        let _ = me.queue.set(RefineQueue::new(Arc::new(move |f: FinalText, refined| {
            if let Some(me) = weak.upgrade() {
                me.emit_final(f, refined);
            }
        })));
        me
    }

    fn queue(&self) -> &Arc<RefineQueue> {
        self.queue.get().expect("queue")
    }

    fn on_message(self: &Arc<Self>, msg: Value, ready_tx: &Mutex<Option<tokio::sync::oneshot::Sender<Result<(), String>>>>) {
        match msg["type"].as_str().unwrap_or("") {
            "ready" => {
                self.ready.store(true, Ordering::SeqCst);
                if let Some(tx) = ready_tx.lock().unwrap().take() {
                    let _ = tx.send(Ok(()));
                }
            }
            "partial" => {
                let channel = msg["channel"].as_u64().unwrap_or(1) as u8;
                self.live.lock().unwrap().insert(channel, msg["text"].as_str().unwrap_or("").to_string());
                self.emit_partial(channel);
            }
            "final" => {
                let channel = msg["channel"].as_u64().unwrap_or(1) as u8;
                self.live.lock().unwrap().remove(&channel);
                let audio: Option<Vec<i16>> = msg["audio"].as_str().and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok()).map(|bytes| bytes.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect());
                let f = FinalText { channel, text: msg["text"].as_str().unwrap_or("").to_string(), speech_final: msg["speechFinal"] == true };
                self.on_final(f, audio);
            }
            "error" => {
                let message = msg["message"].as_str().unwrap_or("speech recognition failed").to_string();
                if let Some(tx) = ready_tx.lock().unwrap().take() {
                    let _ = tx.send(Err(message.clone()));
                }
                (self.sink)(SocketEvent::Error(message));
            }
            "log" => crate::info!("asr", "{}", msg["message"].as_str().unwrap_or("")),
            _ => {}
        }
    }

    /// The second pass starts next to the live model; until it is ready, utterances go out as the live model wrote them.
    fn start_refiner(self: &Arc<Self>, refine: &RefineOptions) {
        let weak = Arc::downgrade(self);
        let weak_exit = weak.clone();
        let ready = self.refiner_ready.clone();
        let worker = Worker::spawn(
            "second pass",
            move |msg| {
                let Some(me) = weak.upgrade() else { return };
                match msg["type"].as_str().unwrap_or("") {
                    "ready" => ready.store(true, Ordering::SeqCst),
                    "refined" => {
                        me.utterances.lock().unwrap().2 += msg["ms"].as_u64().unwrap_or(0);
                        me.queue().resolve(msg["id"].as_u64().unwrap_or(0) as u32, msg["text"].as_str().unwrap_or(""));
                    }
                    "error" => crate::warn!("asr", "second pass: {}", msg["message"].as_str().unwrap_or("")),
                    "log" => crate::info!("asr", "{}", msg["message"].as_str().unwrap_or("")),
                    _ => {}
                }
            },
            move |code| {
                let Some(me) = weak_exit.upgrade() else { return };
                me.refiner_ready.store(false, Ordering::SeqCst);
                *me.refiner.lock().unwrap() = None;
                if !me.closed_by_us.load(Ordering::SeqCst) {
                    crate::warn!("asr", "second pass stopped (code {code}); utterances go out as transcribed live");
                }
                me.queue().flush();
            },
        );
        match worker {
            Ok(w) => {
                // A quarter of the cores (2 to 4): it only works for a moment after each utterance.
                let threads = (std::thread::available_parallelism().map(|n| n.get()).unwrap_or(8) / 4).clamp(2, 4);
                let start = json!({ "libDir": native_lib_dir(), "modelPath": refine.model_path, "threads": threads });
                w.send(FRAME_START_REFINE, start.to_string().into_bytes());
                *self.refiner.lock().unwrap() = Some(w);
            }
            Err(e) => crate::warn!("asr", "second pass could not start: {e}"),
        }
    }

    fn on_final(self: &Arc<Self>, f: FinalText, audio: Option<Vec<i16>>) {
        self.utterances.lock().unwrap().0 += 1;
        let refiner_ready = self.refiner_ready.load(Ordering::SeqCst) && self.refiner.lock().unwrap().is_some();
        let (Some(refine), Some(audio)) = (self.refine.as_ref(), audio.filter(|a| !a.is_empty())) else {
            self.queue().flush();
            return self.emit_final(f, false);
        };
        if !refiner_ready {
            self.queue().flush();
            return self.emit_final(f, false);
        }
        let channel = f.channel;
        let id = self.queue().hold(f);
        match self.refiner.lock().unwrap().as_ref() {
            Some(w) => w.send(FRAME_REFINE, refine_payload(id, &refine.language, &audio)),
            None => self.queue().resolve(id, ""),
        }
        self.emit_partial(channel);
    }

    fn emit_final(&self, f: FinalText, refined: bool) {
        if refined {
            self.utterances.lock().unwrap().1 += 1;
        }
        if !f.text.is_empty() {
            (self.sink)(SocketEvent::Transcript(TranscriptEvent { text: f.text.clone(), is_final: true, speech_final: f.speech_final, confidence: 1.0, speaker: None, channel: Some(channel_name(f.channel)) }));
        }
        // The view clears a side's live words on a final: show what is still in progress there again.
        let live = self.live.lock().unwrap().get(&f.channel).cloned().unwrap_or_default();
        if !live.is_empty() || !self.queue().waiting_text(f.channel).is_empty() {
            self.emit_partial(f.channel);
        }
    }

    /// A channel's live words, after any of its finished text still being written again.
    fn emit_partial(&self, channel: u8) {
        let waiting = self.queue().waiting_text(channel);
        let live = self.live.lock().unwrap().get(&channel).cloned().unwrap_or_default();
        let text = [waiting, live].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return;
        }
        (self.sink)(SocketEvent::Transcript(TranscriptEvent { text, is_final: false, speech_final: false, confidence: 1.0, speaker: None, channel: Some(channel_name(channel)) }));
    }
}

#[async_trait::async_trait]
impl TranscriptionSocket for Arc<LocalAsrSocket> {
    fn is_open(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }

    fn stereo(&self) -> bool {
        true
    }

    async fn connect(&self) -> Result<(), String> {
        let sink = self.sink.clone();
        let id = self.model.on_progress(move |p| sink(SocketEvent::Progress(p)));
        let path = self.model.ensure().await;
        self.model.off_progress(id);
        let model_path = path?;
        if self.closed_by_us.load(Ordering::SeqCst) {
            return Err("stopped".into());
        }
        let (tx, rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
        let ready_tx = Arc::new(Mutex::new(Some(tx)));
        let me = self.clone();
        let rt = ready_tx.clone();
        let exit_me = Arc::downgrade(self);
        let exit_tx = ready_tx.clone();
        let worker = Worker::spawn(
            "speech recognition",
            move |msg| me.on_message(msg, &rt),
            move |code| {
                let Some(me) = exit_me.upgrade() else { return };
                let was_ready = me.ready.swap(false, Ordering::SeqCst);
                *me.child.lock().unwrap() = None;
                if !was_ready {
                    if let Some(tx) = exit_tx.lock().unwrap().take() {
                        let _ = tx.send(Err(tv("The speech engine stopped unexpectedly (code {code}).", &[("code", code.to_string())])));
                    }
                }
                (me.sink)(SocketEvent::Close { code, reason: "speech worker exited".into(), by_us: me.closed_by_us.load(Ordering::SeqCst) });
            },
        )?;
        let threads = (std::thread::available_parallelism().map(|n| n.get()).unwrap_or(8) / 2).clamp(2, 4);
        let start = json!({ "libDir": native_lib_dir(), "modelPath": model_path, "language": self.language, "threads": threads, "keepAudio": self.refine.is_some() });
        worker.send(FRAME_START, start.to_string().into_bytes());
        *self.child.lock().unwrap() = Some(worker);
        match tokio::time::timeout(READY_TIMEOUT, rx).await {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(e))) => return Err(e),
            Ok(Err(_)) => return Err(t("The speech engine stopped unexpectedly (code {code}).").replace("{code}", "?")),
            Err(_) => {
                if let Some(w) = self.child.lock().unwrap().take() {
                    let _ = w.child.lock().unwrap().kill();
                }
                return Err(t("The speech model took too long to start."));
            }
        }
        if let Some(refine) = &self.refine {
            self.start_refiner(refine);
        }
        Ok(())
    }

    fn send_audio(&self, pcm16: &[u8]) {
        if !self.ready.load(Ordering::SeqCst) {
            return;
        }
        if let Some(w) = self.child.lock().unwrap().as_ref() {
            // Whole stereo frames only (16-bit L/R pairs).
            let even = pcm16.len() - pcm16.len() % 4;
            w.send(FRAME_AUDIO, pcm16[..even].to_vec());
        }
    }

    fn flush(&self) {
        self.queue().flush();
    }

    fn close(&self) {
        self.closed_by_us.store(true, Ordering::SeqCst);
        self.ready.store(false, Ordering::SeqCst);
        let (n, refined, ms) = *self.utterances.lock().unwrap();
        if n > 0 {
            crate::info!("asr", "second pass: {refined} of {n} utterances, {} ms average", if refined > 0 { ms / refined } else { 0 });
        }
        if let Some(r) = self.refiner.lock().unwrap().take() {
            r.stop();
        }
        if let Some(c) = self.child.lock().unwrap().take() {
            c.stop();
        }
    }
}

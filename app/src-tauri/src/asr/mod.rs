//! On-device transcription. The model runs in a child process (this same executable started with `--asr-worker`),
//! so inference never blocks the app and a native crash cannot take it down, as the Electron utility process did.
//! Port of electron/asr-worker.ts.
//!
//! Parent → worker, framed on stdin: one byte type, a little-endian u32 length, then the payload.
//!   1 start         JSON { libDir, modelPath, language, threads, keepAudio }
//!   2 audio         16 kHz stereo signed 16-bit, interleaved: left = microphone (you), right = system audio (them)
//!   3 stop
//!   4 start-refine  JSON { libDir, modelPath, threads }      (the second pass, in a worker of its own)
//!   5 refine        u32 id, u8 language length, language, then 16 kHz mono 16-bit PCM
//! Worker → parent: one JSON object per line on stdout:
//!   {"type":"ready"} | {"type":"partial","channel","text"} | {"type":"final","channel","text","speechFinal","audio"?}
//!   {"type":"refined","id","text","ms"} | {"type":"error","message"} | {"type":"log","message"}
//!   `audio` is the utterance (16 kHz mono 16-bit PCM, base64) when keepAudio is on.

pub mod engine;
pub mod ffi;
pub mod history;
pub mod segmenter;

use base64::Engine as _;
use segmenter::{Event, Segmenter};
use serde_json::{json, Value};
use std::io::{BufWriter, Read, Write};
use std::path::PathBuf;

pub const FRAME_START: u8 = 1;
pub const FRAME_AUDIO: u8 = 2;
pub const FRAME_STOP: u8 = 3;
pub const FRAME_START_REFINE: u8 = 4;
pub const FRAME_REFINE: u8 = 5;

pub fn write_frame(w: &mut impl Write, kind: u8, payload: &[u8]) -> std::io::Result<()> {
    w.write_all(&[kind])?;
    w.write_all(&(payload.len() as u32).to_le_bytes())?;
    w.write_all(payload)
}

/// The payload of a refine frame.
pub fn refine_payload(id: u32, language: &str, pcm: &[i16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(5 + language.len() + pcm.len() * 2);
    out.extend_from_slice(&id.to_le_bytes());
    out.push(language.len() as u8);
    out.extend_from_slice(language.as_bytes());
    for s in pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

fn read_frame(r: &mut impl Read) -> std::io::Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0u8; 5];
    match r.read_exact(&mut head) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
    let mut payload = vec![0u8; len];
    r.read_exact(&mut payload)?;
    Ok(Some((head[0], payload)))
}

fn backend() -> i32 {
    std::env::var("MEETINGLY_ASR_BACKEND").ok().and_then(|v| v.parse().ok()).unwrap_or(1) // 1 = CPU
}

fn cpus() -> i64 {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) as i64
}

/// The worker's main loop. Returns when told to stop or when the parent goes away.
pub fn worker_main() {
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut out = BufWriter::new(std::io::stdout().lock());
    let post = |out: &mut BufWriter<std::io::StdoutLock>, msg: Value| {
        let _ = writeln!(out, "{msg}");
        let _ = out.flush();
    };
    let mut segmenters: Vec<Segmenter<engine::Stream>> = Vec::new();
    // The model must outlive its streams; kept here, dropped last.
    let mut model: Option<engine::Model> = None;
    let mut offline: Option<engine::OfflineModel> = None;
    let mut events = Vec::new();

    loop {
        let frame = match read_frame(&mut input) {
            Ok(Some(f)) => f,
            _ => break, // parent closed the pipe
        };
        let result: Result<(), String> = (|| {
            match frame.0 {
                FRAME_START => {
                    let started = std::time::Instant::now();
                    let msg: Value = serde_json::from_slice(&frame.1).map_err(|e| e.to_string())?;
                    let threads = msg["threads"].as_i64().unwrap_or(cpus() / 2).clamp(2, 4) as i32;
                    let language = msg["language"].as_str().unwrap_or("en-US").to_string();
                    let keep = msg["keepAudio"] == true;
                    let m = engine::Model::load(&PathBuf::from(msg["libDir"].as_str().unwrap_or_default()), &PathBuf::from(msg["modelPath"].as_str().unwrap_or_default()), &language, threads, backend())?;
                    segmenters = vec![Segmenter::with_audio(m.open_stream()?, 0, keep), Segmenter::with_audio(m.open_stream()?, 1, keep)];
                    model = Some(m);
                    post(&mut out, json!({ "type": "log", "message": format!("model ready in {} ms, {threads} threads, {language}, 2 channels{}", started.elapsed().as_millis(), if keep { ", second pass on" } else { "" }) }));
                    post(&mut out, json!({ "type": "ready" }));
                }
                FRAME_START_REFINE => {
                    let started = std::time::Instant::now();
                    let msg: Value = serde_json::from_slice(&frame.1).map_err(|e| e.to_string())?;
                    let threads = msg["threads"].as_i64().unwrap_or(2).clamp(1, 4) as i32;
                    let path = PathBuf::from(msg["modelPath"].as_str().unwrap_or_default());
                    offline = Some(engine::OfflineModel::load(&PathBuf::from(msg["libDir"].as_str().unwrap_or_default()), &path, threads, backend())?);
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    post(&mut out, json!({ "type": "log", "message": format!("second pass ready in {} ms, {threads} threads, {name}", started.elapsed().as_millis()) }));
                    post(&mut out, json!({ "type": "ready" }));
                }
                FRAME_REFINE => {
                    let started = std::time::Instant::now();
                    let p = &frame.1;
                    if p.len() < 5 {
                        return Ok(());
                    }
                    let id = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                    let lang_len = p[4] as usize;
                    let language = String::from_utf8_lossy(&p[5..(5 + lang_len).min(p.len())]).into_owned();
                    let pcm: Vec<f32> = p[(5 + lang_len).min(p.len())..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
                    let text = match offline.as_mut() {
                        Some(m) if !pcm.is_empty() => m.run(&pcm, &language).unwrap_or_else(|e| {
                            post(&mut out, json!({ "type": "log", "message": format!("second pass failed: {e}") }));
                            String::new()
                        }),
                        _ => String::new(),
                    };
                    post(&mut out, json!({ "type": "refined", "id": id, "text": text, "ms": started.elapsed().as_millis() as u64 }));
                }
                FRAME_AUDIO if segmenters.len() == 2 => {
                    let samples: Vec<i16> = frame.1.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
                    let frames = samples.len() / 2;
                    let left: Vec<i16> = (0..frames).map(|i| samples[2 * i]).collect();
                    let right: Vec<i16> = (0..frames).map(|i| samples[2 * i + 1]).collect();
                    segmenters[0].push(&left, &mut events)?;
                    segmenters[1].push(&right, &mut events)?;
                }
                FRAME_STOP => {
                    for s in segmenters.iter_mut() {
                        s.end_utterance(true, &mut events)?;
                    }
                }
                _ => {}
            }
            Ok(())
        })();
        for e in events.drain(..) {
            post(&mut out, match e {
                Event::Partial { channel, text } => json!({ "type": "partial", "channel": channel, "text": text }),
                Event::Final { channel, text, speech_final, audio } => {
                    let mut v = json!({ "type": "final", "channel": channel, "text": text, "speechFinal": speech_final });
                    if let Some(a) = audio {
                        let bytes: Vec<u8> = a.iter().flat_map(|s| s.to_le_bytes()).collect();
                        v["audio"] = json!(base64::engine::general_purpose::STANDARD.encode(bytes));
                    }
                    v
                }
            });
        }
        if let Err(message) = result {
            post(&mut out, json!({ "type": "error", "message": message }));
        }
        if frame.0 == FRAME_STOP {
            if !segmenters.is_empty() {
                let stats: Vec<_> = segmenters.iter().map(|s| s.stats.clone()).collect();
                post(&mut out, json!({ "type": "log", "message": format!("stats {}", serde_json::to_string(&stats).unwrap_or_default()) }));
            }
            break;
        }
    }
    drop(segmenters);
    drop(model);
    drop(offline);
}

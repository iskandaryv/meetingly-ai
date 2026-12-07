//! On-device transcription. The model runs in a child process (this same executable started with `--asr-worker`),
//! so inference never blocks the app and a native crash cannot take it down, as the Electron utility process did.
//!
//! Parent → worker, framed on stdin: one byte type, a little-endian u32 length, then the payload.
//!   1 start  JSON { libDir, modelPath, language, threads }
//!   2 audio  16 kHz stereo signed 16-bit, interleaved: left = microphone (you), right = system audio (them)
//!   3 stop
//! Worker → parent: one JSON object per line on stdout:
//!   {"type":"ready"} | {"type":"partial","channel","text"} | {"type":"final","channel","text","speechFinal"}
//!   {"type":"error","message"} | {"type":"log","message"}

pub mod engine;
pub mod ffi;
pub mod segmenter;

use segmenter::{Event, Segmenter};
use serde_json::{json, Value};
use std::io::{BufWriter, Read, Write};
use std::path::PathBuf;

pub const FRAME_START: u8 = 1;
pub const FRAME_AUDIO: u8 = 2;
pub const FRAME_STOP: u8 = 3;

pub fn write_frame(w: &mut impl Write, kind: u8, payload: &[u8]) -> std::io::Result<()> {
    w.write_all(&[kind])?;
    w.write_all(&(payload.len() as u32).to_le_bytes())?;
    w.write_all(payload)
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
    let mut _model: Option<engine::Model> = None;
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
                    let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) as i64;
                    let threads = msg["threads"].as_i64().unwrap_or(cpus / 2).clamp(2, 4) as i32;
                    let backend = std::env::var("MEETINGLY_ASR_BACKEND").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
                    let language = msg["language"].as_str().unwrap_or("en").to_string();
                    let model = engine::Model::load(
                        &PathBuf::from(msg["libDir"].as_str().unwrap_or_default()),
                        &PathBuf::from(msg["modelPath"].as_str().unwrap_or_default()),
                        &language,
                        threads,
                        backend,
                    )?;
                    segmenters = vec![Segmenter::new(model.open_stream()?, 0), Segmenter::new(model.open_stream()?, 1)];
                    _model = Some(model);
                    post(&mut out, json!({ "type": "log", "message": format!("model ready in {} ms, {threads} threads, {language}, 2 channels", started.elapsed().as_millis()) }));
                    post(&mut out, json!({ "type": "ready" }));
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
                Event::Final { channel, text, speech_final } => json!({ "type": "final", "channel": channel, "text": text, "speechFinal": speech_final }),
            });
        }
        if let Err(message) = result {
            post(&mut out, json!({ "type": "error", "message": message }));
        }
        if frame.0 == FRAME_STOP {
            let stats: Vec<_> = segmenters.iter().map(|s| s.stats.clone()).collect();
            post(&mut out, json!({ "type": "log", "message": format!("stats {}", serde_json::to_string(&stats).unwrap_or_default()) }));
            break;
        }
    }
    drop(segmenters);
    drop(_model);
}

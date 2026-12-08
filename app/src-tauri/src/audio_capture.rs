//! Native audio capture (in the Electron app this ran in the panel's web page). Delivers 16 kHz stereo PCM16
//! chunks, interleaved: left = microphone (you), right = system audio (them), plus input levels for the toolbar.
//!
//! "microphone": the default or chosen input device. "system": what the user hears (WASAPI loopback on Windows,
//! a CoreAudio tap on macOS 14.6+, a "Monitor of …" input on Linux). "both": one per channel.
//! Not carried over from the browser: echo cancellation, noise suppression and automatic gain on the microphone.

use crate::i18n::t;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RATE: usize = 16_000;
/// One chunk: 100 ms of stereo audio.
const CHUNK_FRAMES: usize = 1600;
const LEVEL_EVERY: Duration = Duration::from_millis(120);
/// A captured side that falls this far behind the other is padded with silence instead of holding the chunk.
const MAX_LAG_FRAMES: usize = 4 * CHUNK_FRAMES;

#[derive(Serialize, Clone)]
pub struct InputDevice {
    pub id: String,
    pub label: String,
    #[serde(rename = "isMonitor")]
    pub is_monitor: bool,
}

fn device_name(d: &cpal::Device) -> String {
    d.description().map(|x| x.name().to_string()).unwrap_or_else(|_| "?".into())
}

fn is_monitor(label: &str) -> bool {
    let l = label.to_lowercase();
    ["monitor of", "blackhole", "loopback", "stereo mix", "what u hear"].iter().any(|k| l.contains(k))
}

/// Input devices (the device name is its id: stable across runs).
pub fn list_inputs() -> Vec<InputDevice> {
    let host = cpal::default_host();
    host.input_devices()
        .map(|ds| {
            ds.map(|d| {
                let name = device_name(&d);
                InputDevice { id: name.clone(), is_monitor: is_monitor(&name), label: name }
            })
            .collect()
        })
        .unwrap_or_default()
}

/// Turns one device's audio (any rate, any channel count) into 16 kHz mono: channels averaged, a box filter as
/// a simple anti-alias low-pass, then linear interpolation.
struct Resampler {
    ratio: f64,
    /// Position of the next output sample, counted from the last sample of the previous block.
    pos: f64,
    taps: usize,
    window: std::collections::VecDeque<f32>,
    prev: Option<f32>,
}

impl Resampler {
    fn new(rate: u32) -> Resampler {
        let ratio = rate as f64 / RATE as f64;
        Resampler { ratio, pos: 0.0, taps: ratio.ceil().max(1.0) as usize, window: Default::default(), prev: None }
    }

    fn process(&mut self, mono: &[f32], out: &mut Vec<f32>) {
        if mono.is_empty() {
            return;
        }
        // Box filter over `taps` samples, continuing across blocks.
        let mut buf = Vec::with_capacity(mono.len() + 1);
        buf.extend(self.prev);
        for &x in mono {
            self.window.push_back(x);
            if self.window.len() > self.taps {
                self.window.pop_front();
            }
            buf.push(self.window.iter().sum::<f32>() / self.window.len() as f32);
        }
        // Linear interpolation at the output rate; index 0 is the previous block's last sample.
        while self.pos + 1.0 < buf.len() as f64 {
            let i = self.pos.floor() as usize;
            let frac = (self.pos - i as f64) as f32;
            out.push(buf[i] * (1.0 - frac) + buf[i + 1] * frac);
            self.pos += self.ratio;
        }
        self.pos -= (buf.len() - 1) as f64;
        self.prev = buf.last().copied();
    }
}

/// Samples from a device callback, already mono, waiting for the mixing thread.
#[derive(Default)]
struct Inbox {
    samples: Vec<f32>,
}

fn open_input(device: &cpal::Device, config: cpal::SupportedStreamConfig, inbox: Arc<Mutex<Inbox>>) -> Result<cpal::Stream, String> {
    let channels = config.channels().max(1) as usize;
    // WASAPI reports an overrun as a loopback stream starts: routine, so only in the debug log.
    let err = |e| crate::debug!("audio", "stream error: {e}");
    macro_rules! build {
        ($t:ty, $conv:expr) => {{
            let inbox = inbox.clone();
            device.build_input_stream::<$t, _, _>(
                config.config(),
                move |data: &[$t], _| {
                    let mut b = inbox.lock().unwrap();
                    for frame in data.chunks(channels) {
                        let sum: f32 = frame.iter().map(|&s| $conv(s)).sum();
                        b.samples.push(sum / frame.len() as f32);
                    }
                },
                err,
                Some(Duration::from_secs(5)),
            )
        }};
    }
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => build!(f32, |s: f32| s),
        cpal::SampleFormat::I16 => build!(i16, |s: i16| s as f32 / 32768.0),
        cpal::SampleFormat::I32 => build!(i32, |s: i32| s as f32 / 2_147_483_648.0),
        cpal::SampleFormat::U16 => build!(u16, |s: u16| (s as f32 - 32768.0) / 32768.0),
        other => return Err(format!("unsupported sample format {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

pub type OnChunk = Arc<dyn Fn(Vec<u8>) + Send + Sync>;
pub type OnLevels = Arc<dyn Fn(Option<f32>, Option<f32>) + Send + Sync>;

pub struct AudioCapture {
    stop: Arc<AtomicBool>,
    pub warnings: Vec<String>,
}

impl AudioCapture {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

fn mic_error(e: &str) -> String {
    if e.to_lowercase().contains("denied") || e.contains("0x80070005") {
        if cfg!(target_os = "macos") {
            t("Microphone access was denied. Allow Meetingly in System Settings → Privacy & Security → Microphone.")
        } else {
            t("Microphone access was denied. Allow it in Windows Settings → Privacy → Microphone.")
        }
    } else {
        format!("Microphone error: {e}")
    }
}

fn system_hint() -> String {
    if cfg!(target_os = "macos") {
        t("System audio needs macOS 14.6 or newer and Screen & System Audio Recording permission for Meetingly (System Settings → Privacy & Security).")
    } else if cfg!(target_os = "linux") {
        t("On Linux, pick the \"Monitor of …\" input device in Settings to capture system audio.")
    } else {
        t("System audio capture is not available on this machine. It records the Windows default output device.")
    }
}

/// Starts capturing. The streams live on a thread of their own (they can't move between threads everywhere).
pub fn start(source: &str, device_id: &str, on_chunk: OnChunk, on_levels: OnLevels) -> Result<AudioCapture, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<Vec<String>, String>>();
    let (source, device_id, stop_flag) = (source.to_string(), device_id.to_string(), stop.clone());
    std::thread::Builder::new()
        .name("audio-capture".into())
        .spawn(move || {
            let host = cpal::default_host();
            let mut warnings = vec![];
            let mut streams = vec![];
            let mut sides: Vec<(bool, Arc<Mutex<Inbox>>, Resampler)> = vec![]; // (is_microphone, inbox, resampler)
            if source == "microphone" || source == "both" {
                crate::info!("audio", "opening the microphone");
                let device = if device_id.is_empty() {
                    host.default_input_device()
                } else {
                    host.input_devices().ok().and_then(|mut ds| ds.find(|d| device_name(d) == device_id)).or_else(|| {
                        warnings.push(t("The selected microphone was not found. Pick another one in Settings."));
                        host.default_input_device()
                    })
                };
                let opened = device.ok_or_else(|| "no microphone".to_string()).and_then(|d| {
                    let config = d.default_input_config().map_err(|e| e.to_string())?;
                    let inbox = Arc::new(Mutex::new(Inbox::default()));
                    let rate = config.sample_rate();
                    let s = open_input(&d, config, inbox.clone())?;
                    crate::info!("audio", "microphone: {} at {rate} Hz", device_name(&d));
                    Ok((s, inbox, rate))
                });
                match opened {
                    Ok((s, inbox, rate)) => {
                        streams.push(s);
                        sides.push((true, inbox, Resampler::new(rate)));
                    }
                    Err(e) if source == "microphone" => return ready_tx.send(Err(mic_error(&e))).unwrap_or(()),
                    Err(e) => warnings.push(mic_error(&e)),
                }
            }
            if source == "system" || source == "both" {
                crate::info!("audio", "opening system audio");
                // Loopback: an input stream opened on the output device records what the computer plays.
                let opened = host.default_output_device().ok_or_else(|| "no output device".to_string()).and_then(|d| {
                    let config = d.default_output_config().map_err(|e| e.to_string())?;
                    let inbox = Arc::new(Mutex::new(Inbox::default()));
                    let rate = config.sample_rate();
                    let s = open_input(&d, config, inbox.clone())?;
                    crate::info!("audio", "system audio: {} at {rate} Hz", device_name(&d));
                    Ok((s, inbox, rate))
                });
                match opened {
                    Ok((s, inbox, rate)) => {
                        streams.push(s);
                        sides.push((false, inbox, Resampler::new(rate)));
                    }
                    Err(e) => {
                        crate::warn!("audio", "system audio failed: {e}");
                        if source == "system" || sides.is_empty() {
                            return ready_tx.send(Err(system_hint())).unwrap_or(());
                        }
                        warnings.push(system_hint());
                    }
                }
            }
            if sides.is_empty() {
                return ready_tx.send(Err(t("No audio source could be opened"))).unwrap_or(());
            }
            let _ = ready_tx.send(Ok(warnings));

            // Mixing: both sides resampled into their queues; a chunk goes out when every captured side has 100 ms
            // (a side that lags far behind is padded with silence so the other never stalls).
            let mut mic_q: Vec<f32> = vec![];
            let mut sys_q: Vec<f32> = vec![];
            let has_mic = sides.iter().any(|s| s.0);
            let has_sys = sides.iter().any(|s| !s.0);
            let mut last_levels = Instant::now();
            let mut last_report = Instant::now();
            let mut peak = (0f32, 0f32);
            let (mut mic_level, mut sys_level) = (0f32, 0f32);
            while !stop_flag.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(40));
                for (is_mic, inbox, resampler) in sides.iter_mut() {
                    let raw = std::mem::take(&mut inbox.lock().unwrap().samples);
                    let q = if *is_mic { &mut mic_q } else { &mut sys_q };
                    resampler.process(&raw, q);
                }
                loop {
                    let mic_ready = !has_mic || mic_q.len() >= CHUNK_FRAMES;
                    let sys_ready = !has_sys || sys_q.len() >= CHUNK_FRAMES;
                    let lagging = mic_q.len().max(sys_q.len()) >= MAX_LAG_FRAMES;
                    if !(mic_ready && sys_ready) && !lagging {
                        break;
                    }
                    if mic_q.is_empty() && sys_q.is_empty() {
                        break;
                    }
                    let take = |q: &mut Vec<f32>| -> Vec<f32> {
                        let n = q.len().min(CHUNK_FRAMES);
                        let mut part: Vec<f32> = q.drain(..n).collect();
                        part.resize(CHUNK_FRAMES, 0.0);
                        part
                    };
                    let (m, s) = (take(&mut mic_q), take(&mut sys_q));
                    let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
                    mic_level = (rms(&m) * 4.0).min(1.0);
                    sys_level = (rms(&s) * 4.0).min(1.0);
                    let to16 = |v: f32| {
                        let s = v.clamp(-1.0, 1.0);
                        (if s < 0.0 { s * 32768.0 } else { s * 32767.0 }) as i16
                    };
                    let mut pcm = Vec::with_capacity(CHUNK_FRAMES * 4);
                    for i in 0..CHUNK_FRAMES {
                        pcm.extend_from_slice(&to16(m[i]).to_le_bytes());
                        pcm.extend_from_slice(&to16(s[i]).to_le_bytes());
                    }
                    on_chunk(pcm);
                }
                if last_levels.elapsed() >= LEVEL_EVERY {
                    last_levels = Instant::now();
                    on_levels(has_mic.then_some(mic_level), has_sys.then_some(sys_level));
                    peak = (peak.0.max(mic_level), peak.1.max(sys_level));
                }
                // The loudest level of each side every 10 s, in the debug log (diagnosing "it hears nothing").
                if last_report.elapsed() >= Duration::from_secs(10) {
                    last_report = Instant::now();
                    crate::debug!("audio", "peak levels: microphone {:.3}, system {:.3}", peak.0, peak.1);
                    peak = (0.0, 0.0);
                }
            }
            drop(streams);
            crate::info!("audio", "capture stopped");
        })
        .map_err(|e| e.to_string())?;
    // The first time, macOS asks the user to allow the microphone and system audio: opening waits for that answer.
    match ready_rx.recv_timeout(Duration::from_secs(120)) {
        Ok(Ok(warnings)) => Ok(AudioCapture { stop, warnings }),
        Ok(Err(e)) => Err(e),
        Err(_) => {
            stop.store(true, Ordering::SeqCst);
            Err(t("No audio source could be opened"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_48k_to_16k_and_keeps_a_tone() {
        let mut r = Resampler::new(48_000);
        let mut out = vec![];
        // 1 s of a 440 Hz tone in 10 ms blocks.
        for block in 0..100 {
            let input: Vec<f32> = (0..480).map(|i| ((block * 480 + i) as f32 * 2.0 * std::f32::consts::PI * 440.0 / 48_000.0).sin() * 0.5).collect();
            r.process(&input, &mut out);
        }
        assert!((out.len() as i64 - 16_000).abs() <= 2, "{}", out.len());
        let rms = (out.iter().map(|x| x * x).sum::<f32>() / out.len() as f32).sqrt();
        assert!(rms > 0.3 && rms < 0.37, "{rms}"); // 0.5 amplitude sine: rms 0.354, barely touched by the filter
    }

    #[test]
    fn resamples_44_1k() {
        let mut r = Resampler::new(44_100);
        let mut out = vec![];
        for _ in 0..10 {
            r.process(&vec![0.25; 4410], &mut out);
        }
        assert!((out.len() as i64 - 16_000).abs() <= 3, "{}", out.len());
        assert!(out.iter().skip(10).all(|&x| (x - 0.25).abs() < 1e-4));
    }
}

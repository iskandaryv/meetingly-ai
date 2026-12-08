//! Step 1 spike: native audio capture. Opens the default microphone and the system sound (WASAPI loopback on
//! Windows, a CoreAudio tap on macOS 14.6+) for a few seconds and reports only formats and levels. Nothing is kept.
//!   meetingly.exe --audio-spike [seconds]

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Levels {
    frames: u64,
    sum_sq: f64,
    samples: u64,
    peak: f32,
    callbacks: u64,
    first_after_ms: Option<u128>,
}

fn open(device: &cpal::Device, config: cpal::SupportedStreamConfig, started: Instant) -> Result<(cpal::Stream, Arc<Mutex<Levels>>), String> {
    let levels = Arc::new(Mutex::new(Levels::default()));
    let channels = config.channels() as u64;
    let sink = levels.clone();
    let take = move |data: &[f32]| {
        let mut l = sink.lock().unwrap();
        l.callbacks += 1;
        if l.first_after_ms.is_none() {
            l.first_after_ms = Some(started.elapsed().as_millis());
        }
        l.frames += data.len() as u64 / channels;
        for &s in data {
            l.sum_sq += (s as f64) * (s as f64);
            l.peak = l.peak.max(s.abs());
        }
        l.samples += data.len() as u64;
    };
    let err = |e| eprintln!("stream error: {e}");
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => {
            let take = take;
            device.build_input_stream::<f32, _, _>(config.config(), move |d, _| take(d), err, Some(Duration::from_secs(5)))
        }
        cpal::SampleFormat::I16 => {
            let take = take;
            device.build_input_stream::<i16, _, _>(
                config.config(),
                move |d, _| take(&d.iter().map(|&s| s as f32 / 32768.0).collect::<Vec<_>>()),
                err,
                Some(Duration::from_secs(5)),
            )
        }
        other => return Err(format!("sample format {other:?} not handled in the spike")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, levels))
}

fn report(name: &str, config: &cpal::SupportedStreamConfig, levels: &Levels, seconds: f64) -> Value {
    let rms = if levels.samples > 0 { (levels.sum_sq / levels.samples as f64).sqrt() } else { 0.0 };
    json!({
        "device": name,
        "rate": config.sample_rate(),
        "channels": config.channels(),
        "format": format!("{:?}", config.sample_format()),
        "callbacks": levels.callbacks,
        "firstAudioAfterMs": levels.first_after_ms,
        "framesReceived": levels.frames,
        "framesExpected": (config.sample_rate() as f64 * seconds) as u64,
        "rmsDbfs": if rms > 0.0 { (20.0 * rms.log10() * 10.0).round() / 10.0 } else { f64::NEG_INFINITY },
        "peak": (levels.peak * 1000.0).round() / 1000.0,
    })
}

pub fn run(args: &[String]) -> Result<(), String> {
    let seconds: f64 = args.first().and_then(|s| s.parse().ok()).unwrap_or(5.0);
    let host = cpal::default_host();
    let started = Instant::now();
    let name = |d: &cpal::Device| d.description().map(|x| x.name().to_string()).unwrap_or_else(|_| "?".into());

    let mic = host.default_input_device().ok_or("no microphone")?;
    let mic_config = mic.default_input_config().map_err(|e| e.to_string())?;
    let speakers = host.default_output_device().ok_or("no output device")?;
    // Loopback: an input stream opened on the output device records what the computer plays.
    let loop_config = speakers.default_output_config().map_err(|e| e.to_string())?;

    let (mic_stream, mic_levels) = open(&mic, mic_config.clone(), started)?;
    let (loop_stream, loop_levels) = open(&speakers, loop_config.clone(), started)?;
    std::thread::sleep(Duration::from_secs_f64(seconds));
    drop(mic_stream);
    drop(loop_stream);

    let out = json!({
        "host": format!("{:?}", host.id()),
        "seconds": seconds,
        "microphone": report(&name(&mic), &mic_config, &mic_levels.lock().unwrap(), seconds),
        "systemSound": report(&name(&speakers), &loop_config, &loop_levels.lock().unwrap(), seconds),
    });
    println!("AUDIO_REPORT {out}");
    Ok(())
}

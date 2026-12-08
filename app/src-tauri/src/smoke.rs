//! End-to-end self-check of the running app (the Electron app's smoke.ts, smaller): IGPT_SMOKE=1 starts the app on
//! the given profile, waits for both windows, plays a speech file through on-device transcription as the other side
//! of a call (no microphone), asks the AI once, takes a screenshot, prints SMOKE_REPORT {json} and quits.
//!   IGPT_SMOKE=1 IGPT_SMOKE_WAV=<16 kHz mono 16-bit wav> MEETINGLY_USER_DATA=<temp dir> meetingly.exe

use crate::app::App;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn read_wav(path: &str) -> Option<Vec<i16>> {
    let bytes = std::fs::read(path).ok()?;
    let data = bytes.windows(4).position(|w| w == b"data")?;
    Some(bytes[data + 8..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect())
}

/// IGPT_SMOKE=shots: the panel on each tab, the toolbar and panel area saved as PNGs in IGPT_SMOKE_SHOTS (needs
/// "stealth": false in the profile's settings, or the windows are left out of the capture). Then quits.
fn shots(app: Arc<App>) {
    tauri::async_runtime::spawn(async move {
        let dir = std::path::PathBuf::from(std::env::var("IGPT_SMOKE_SHOTS").unwrap_or_else(|_| std::env::temp_dir().join("meetingly-shots").to_string_lossy().into_owned()));
        let _ = std::fs::create_dir_all(&dir);
        tokio::time::sleep(Duration::from_secs(4)).await;
        for tab in ["answers", "transcript", "settings"] {
            app.windows.show_panel(tab, false);
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let shot = tokio::task::spawn_blocking(|| -> Result<xcap::image::RgbaImage, String> {
                let m = xcap::Monitor::all().map_err(|e| e.to_string())?.into_iter().find(|m| m.is_primary().unwrap_or(false)).ok_or("no monitor")?;
                m.capture_image().map_err(|e| e.to_string())
            })
            .await;
            let (Some(main), Some(chat)) = (app.windows.get("main"), app.windows.get("chat")) else { continue };
            let scale = main.scale_factor().unwrap_or(1.0);
            let (mp, cp, cs) = (main.outer_position().unwrap(), chat.outer_position().unwrap(), chat.outer_size().unwrap());
            if let Ok(Ok(img)) = shot {
                let x = (cp.x.min(mp.x) - 10).max(0) as u32;
                let y = (mp.y - 10).max(0) as u32;
                let w = (cs.width + 20).min(img.width().saturating_sub(x));
                let h = ((cp.y + cs.height as i32 - mp.y) as u32 + 20).min(img.height().saturating_sub(y));
                let crop = xcap::image::imageops::crop_imm(&img, x, y, w, h).to_image();
                let _ = crop.save(dir.join(format!("{tab}.png")));
            }
            let _ = scale;
        }
        println!("SMOKE_SHOTS {}", dir.display());
        app.quit();
    });
}

pub fn start(app: Arc<App>) {
    if std::env::var("IGPT_SMOKE").as_deref() == Ok("shots") {
        return shots(app);
    }
    tauri::async_runtime::spawn(async move {
        let started = Instant::now();
        let mut report = json!({});
        tokio::time::sleep(Duration::from_secs(4)).await;
        app.windows.show_panel("transcript", false);
        // A new window shows once its page has loaded (up to 3 s).
        tokio::time::sleep(Duration::from_secs(4)).await;
        report["windows"] = json!({ "main": app.windows.is_visible("main"), "chat": app.windows.is_visible("chat") });

        // Transcription: a speech file as "them", fed through the real session and speech worker.
        let heard = Arc::new(Mutex::new(vec![]));
        let h = heard.clone();
        app.session.events.on("utterance", move |u| h.lock().unwrap().push(u["text"].as_str().unwrap_or("").to_string()));
        match std::env::var("IGPT_SMOKE_WAV").ok().and_then(|p| read_wav(&p)) {
            Some(speech) => {
                let t0 = Instant::now();
                match app.session.start().await {
                    Ok(_) => {
                        report["listenStartMs"] = json!(t0.elapsed().as_millis() as u64);
                        let mut samples = speech;
                        samples.extend(std::iter::repeat(0).take(16_000 * 2));
                        for chunk in samples.chunks(1600) {
                            let mut stereo = Vec::with_capacity(chunk.len() * 4);
                            for &s in chunk {
                                stereo.extend_from_slice(&0i16.to_le_bytes());
                                stereo.extend_from_slice(&s.to_le_bytes());
                            }
                            app.session.send_audio(&stereo);
                            tokio::time::sleep(Duration::from_millis(20)).await;
                        }
                        let deadline = Instant::now() + Duration::from_secs(20);
                        while heard.lock().unwrap().is_empty() && Instant::now() < deadline {
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        }
                        report["utterances"] = json!(heard.lock().unwrap().clone());
                        report["transcript"] = json!(app.session.transcript());
                        // Discard: the smoke run leaves no meeting and no transcript file behind.
                        app.session.cancel();
                    }
                    Err(e) => report["listenError"] = json!(e),
                }
            }
            None => report["listen"] = json!("skipped (no IGPT_SMOKE_WAV)"),
        }

        // One AI request through the relay (signed out: the relay's own answer, worded for the user).
        let t0 = Instant::now();
        app.chat.clone().send("Reply with the word OK.".into(), None).await;
        let last = app.chat.history().last().cloned();
        report["chat"] = json!({ "ms": t0.elapsed().as_millis() as u64, "kind": last.as_ref().map(|m| m.kind.clone()), "text": last.map(|m| m.text.chars().take(160).collect::<String>()) });
        report["plan"] = app.plan.state();
        report["cloud"] = app.cloud.state();

        let t0 = Instant::now();
        report["screenshot"] = match tokio::task::spawn_blocking(crate::screen_capture::capture_screen).await {
            Ok(Ok(c)) => json!({ "ms": t0.elapsed().as_millis() as u64, "size": format!("{}x{}", c.width, c.height), "jpegBytes": c.base64.len() * 3 / 4 }),
            Ok(Err(e)) => json!({ "error": e }),
            Err(e) => json!({ "error": e.to_string() }),
        };
        report["settingsVersion"] = app.settings.view()["version"].clone();
        report["totalMs"] = json!(started.elapsed().as_millis() as u64);
        let ok = report["windows"]["main"] == true && report["windows"]["chat"] == true && report["chat"]["kind"].is_string();
        report["ok"] = Value::Bool(ok);
        println!("SMOKE_REPORT {report}");
        crate::info!("smoke", "{report}");
        app.quit();
    });
}

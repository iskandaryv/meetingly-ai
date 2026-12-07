//! Meetingly desktop app, Rust/Tauri port. Work in progress: today this is the window spike (step 1 of the port):
//! the two overlay windows with the real interface, and a self-check of what Windows reports about them.

pub mod asr;
pub mod asr_model;
pub mod audio_capture;
pub mod chat;
pub mod cloud;
pub mod deepgram;
pub mod events;
pub mod llm;
pub mod local_asr;
pub mod own_key;
pub mod plan;
pub mod refine_queue;
pub mod reports;
pub mod secret_box;
pub mod i18n;
#[macro_use]
pub mod logger;
pub mod meetings;
pub mod session;
pub mod settings;
pub mod shared;
pub mod suggestions;
pub mod transcript_files;
pub mod transcription;
mod asr_spike;
mod audio_spike;
mod spike;

use serde_json::Value;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const BRIDGE: &str = include_str!("bridge.js");

fn platform() -> &'static str {
    if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    }
}

/// The renderer's `window.api.invoke(channel, ...args)` arrives here (bridge.js).
#[tauri::command]
fn ipc_invoke(app: AppHandle, window: WebviewWindow, channel: String, args: Vec<Value>) -> Result<Value, String> {
    spike::handle(&app, &window, &channel, args)
}

/// One frameless overlay window: transparent, above everything, off the taskbar, hidden from screen capture, and
/// created hidden so it can be shown without taking focus from the meeting app.
fn overlay(app: &AppHandle, kind: &str, size: (f64, f64), at: (f64, f64), focusable: bool) -> tauri::Result<WebviewWindow> {
    // The interface picks its window from the URL hash (src/main.tsx); set it before any page script runs.
    let init = format!(
        "if (!location.hash) history.replaceState(null, '', '#{kind}');\n{}",
        BRIDGE.replace("__PLATFORM__", platform())
    ) + "
window.addEventListener('error', (e) => window.api.invoke('app:log', { level: 'error', scope: 'page', message: String(e.message) }));";
    WebviewWindowBuilder::new(app, kind, WebviewUrl::App("index.html".into()))
        .title("Meetingly")
        .inner_size(size.0, size.1)
        .position(at.0, at.1)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        // MEETINGLY_SPIKE_VISIBLE=1 lets a screenshot see the windows (spike only).
        .content_protected(std::env::var("MEETINGLY_SPIKE_VISIBLE").is_err())
        .focused(false)
        .focusable(focusable)
        .visible(false)
        .initialization_script(init)
        .build()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    // The same executable is also the speech worker (asr/mod.rs) and the speech spike.
    if args.get(1).map(String::as_str) == Some("--asr-worker") {
        asr::worker_main();
        return;
    }
    if args.get(1).map(String::as_str) == Some("--audio-spike") {
        if let Err(e) = audio_spike::run(&args[2..]) {
            eprintln!("audio spike failed: {e}");
            std::process::exit(1);
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("--asr-spike") {
        if let Err(e) = asr_spike::run(&args[2..]) {
            eprintln!("asr spike failed: {e}");
            std::process::exit(1);
        }
        return;
    }
    tauri::Builder::default()
        .manage(spike::State::default())
        .invoke_handler(tauri::generate_handler![ipc_invoke])
        .setup(|app| {
            let handle = app.handle().clone();
            let monitor = app.primary_monitor()?.ok_or("no monitor")?;
            let scale = monitor.scale_factor();
            let width = monitor.size().width as f64 / scale;
            // Sizes from electron/windows/config.ts: the toolbar centred near the top, the panel under it.
            let main = overlay(&handle, "main", (360.0, 44.0), ((width - 360.0) / 2.0, 40.0), true)?;
            // Like the Electron app, the benchmark opens only the toolbar at startup (the panel is created on demand).
            if std::env::var("MEETINGLY_BENCH").is_ok() {
                return Ok(());
            }
            let chat = overlay(&handle, "chat", (528.0, 380.0), ((width - 528.0) / 2.0, 80.0), true)?;
            spike::start(handle, vec![main, chat]);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Meetingly");
}

#[allow(dead_code)]
fn _assert_manager(app: &AppHandle) {
    let _ = app.get_webview_window("main");
}

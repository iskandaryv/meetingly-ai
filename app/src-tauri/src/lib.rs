//! Meetingly desktop app, Rust/Tauri port of the Electron app (app/electron). The React interface (app/src) runs
//! unchanged: bridge.js gives it the same `window.api` the Electron preload did, over Tauri commands and events.

pub mod app;
pub mod asr;
pub mod asr_model;
pub mod audio_capture;
pub mod chat;
mod chat_sim;
pub mod cloud;
pub mod deepgram;
pub mod events;
pub mod i18n;
pub mod llm;
pub mod local_asr;
#[macro_use]
pub mod logger;
pub mod meetings;
pub mod own_key;
pub mod plan;
pub mod refine_queue;
pub mod reports;
pub mod screen_capture;
pub mod secret_box;
pub mod session;
pub mod settings;
pub mod shared;
pub mod smoke;
pub mod suggestions;
pub mod transcript_files;
pub mod transcription;
pub mod updater;
pub mod windows;
mod asr_spike;
mod audio_spike;

use serde_json::Value;
use std::sync::Arc;
use tauri::{Manager, WebviewWindow};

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
async fn ipc_invoke(window: WebviewWindow, channel: String, args: Vec<Value>) -> Result<Value, String> {
    // Only the app's own page may call in (Electron's trustedFrame).
    match window.url() {
        Ok(u) if windows::is_app_url(&u) => {}
        other => {
            crate::warn!("ipc", "refused {channel} from {:?}", other.map(|u| u.to_string()));
            return Err("Untrusted IPC sender".into());
        }
    }
    let app = window.app_handle().state::<Arc<app::App>>().inner().clone();
    let label = window.label().to_string();
    let result = app.invoke(&label, &channel, args).await;
    if let Err(e) = &result {
        crate::error!("ipc", "{channel}: {e}");
    }
    result
}

fn dev_tool(args: &[String]) -> bool {
    let run = |r: Result<(), String>, what: &str| {
        if let Err(e) = r {
            eprintln!("{what} failed: {e}");
            std::process::exit(1);
        }
    };
    match args.get(1).map(String::as_str) {
        // The same executable is also the speech worker (asr/mod.rs).
        Some("--asr-worker") => asr::worker_main(),
        Some("--audio-spike") => run(audio_spike::run(&args[2..]), "audio spike"),
        Some("--asr-spike") => run(asr_spike::run(&args[2..]), "asr spike"),
        Some("--chat-sim") => run(chat_sim::run(&args[2..]), "chat simulator"),
        _ => return false,
    }
    true
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    if dev_tool(&args) {
        return;
    }
    let bridge = BRIDGE.replace("__PLATFORM__", platform())
        + "\nwindow.addEventListener('error', (e) => window.api.invoke('app:log', { level: 'error', scope: 'page', message: String(e.message) }));";
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(a) = app.try_state::<Arc<app::App>>() {
                a.windows.center_main();
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![ipc_invoke])
        .setup(move |tauri_app| {
            let handle = tauri_app.handle().clone();
            let app = app::App::start(&handle, bridge.clone())?;
            tauri_app.manage(app.clone());
            #[cfg(target_os = "macos")]
            tauri_app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            app.windows.create_main();
            if let Err(e) = app.create_tray() {
                crate::warn!("app", "tray: {e}");
            }
            if std::env::var("IGPT_SMOKE").is_ok() {
                smoke::start(app.clone());
            }
            updater::start(app.clone());
            // MEETINGLY_AUTOSTART=listen opens the live transcript and starts listening once the windows are up (manual
            // testing; the user stops it from the toolbar).
            if std::env::var("MEETINGLY_AUTOSTART").as_deref() == Ok("listen") && std::env::var("IGPT_SMOKE").is_err() {
                let a = app.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
                    a.windows.show_panel("transcript", false);
                    match a.session.start().await {
                        Ok(_) => crate::info!("app", "autostart: recording"),
                        Err(e) => crate::warn!("app", "autostart failed: {e}"),
                    }
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Meetingly")
        .run(|handle, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                // Closing the last window hides everything (the tray stays); only Quit exits.
                if code.is_none() {
                    api.prevent_exit();
                }
                let _ = handle;
            }
        });
}

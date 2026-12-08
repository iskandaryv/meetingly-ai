//! Self-updates for the Rust app (the Electron app's updater.ts rules, on Tauri's signed updater): at launch the app
//! checks, and an update found then installs right away (before a meeting starts); while running it checks every few
//! hours and downloads in the background, and that update installs when the app quits. Never mid-session.
//! The feed is its own (download/rust/latest.json), so Electron installs are not touched by it.
//! MEETINGLY_UPDATE_URL points the app at another feed.

use crate::app::App;
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri_plugin_updater::{Update, UpdaterExt};

const FEED_URL: &str = "https://meetinglyai.com/download/rust/latest.json";
const CHECK_INTERVAL: Duration = Duration::from_secs(4 * 60 * 60);
/// An update ready this soon after launch installs right away: the app restarts on the new version.
const LAUNCH_WINDOW: Duration = Duration::from_secs(10 * 60);
/// Long enough to read "Updating…" on the toolbar.
const NOTICE: Duration = Duration::from_millis(1500);

/// A downloaded update waiting for the app to quit.
pub static PENDING: Mutex<Option<(Update, Vec<u8>)>> = Mutex::new(None);

pub fn start(app: Arc<App>) {
    if cfg!(debug_assertions) || std::env::var("IGPT_SMOKE").is_ok() {
        return;
    }
    let launched = Instant::now();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        loop {
            check(&app, launched).await;
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
}

async fn check(app: &Arc<App>, launched: Instant) {
    if PENDING.lock().unwrap().is_some() {
        return;
    }
    let feed = std::env::var("MEETINGLY_UPDATE_URL").unwrap_or_else(|_| FEED_URL.into());
    let updater = match feed.parse().map_err(|e: url::ParseError| e.to_string()).and_then(|u| app.handle.updater_builder().endpoints(vec![u]).map_err(|e| e.to_string())).and_then(|b| b.build().map_err(|e| e.to_string())) {
        Ok(u) => u,
        Err(e) => return crate::warn!("updater", "{e}"),
    };
    let update = match updater.check().await {
        Ok(Some(u)) => u,
        Ok(None) => return,
        Err(e) => return crate::warn!("updater", "check failed: {e}"),
    };
    crate::info!("updater", "update available: {}", update.version);
    let bytes = match update.download(|_, _| {}, || {}).await {
        Ok(b) => b,
        Err(e) => return crate::warn!("updater", "download failed: {e}"),
    };
    // MEETINGLY_UPDATE_DRYRUN=1: check, download and verify the signature, install nothing (testing the feed).
    if std::env::var("MEETINGLY_UPDATE_DRYRUN").is_ok() {
        crate::info!("updater", "dry run: {} downloaded ({} bytes) and verified, not installed", update.version, bytes.len());
        return;
    }
    let idle = app.session.status() == "idle";
    if launched.elapsed() < LAUNCH_WINDOW && idle {
        crate::info!("updater", "installing {} now", update.version);
        app.windows.broadcast("update:state", json!({ "status": "installing", "version": update.version }));
        tokio::time::sleep(NOTICE).await;
        if let Err(e) = update.install(&bytes) {
            crate::warn!("updater", "install failed: {e}");
            return;
        }
        app.handle.restart();
    } else {
        crate::info!("updater", "update downloaded, installs on quit: {}", update.version);
        *PENDING.lock().unwrap() = Some((update, bytes));
    }
}

/// Called on quit: a downloaded update goes in now (the installer takes over from here).
pub fn install_pending() -> bool {
    let Some((update, bytes)) = PENDING.lock().unwrap().take() else { return false };
    crate::info!("updater", "installing {} on quit", update.version);
    update.install(&bytes).is_ok()
}

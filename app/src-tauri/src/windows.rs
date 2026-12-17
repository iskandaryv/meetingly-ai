//! The toolbar ("main") and the panel attached right under it ("chat") (port of electron/windows/WindowManager.ts).
//! Works in logical pixels like the Electron code. Events: "state" (WindowsState).

use crate::events::Events;
use serde_json::{json, Value};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const KINDS: [&str; 2] = ["main", "chat"];
pub const SUGGESTIONS_WIDTH: f64 = 200.0;
const PANEL_OVERLAP: f64 = 4.0;
const MAIN_TOP_MARGIN: f64 = 40.0;
const MOVE_STEP: f64 = 48.0;

struct Spec {
    width: f64,
    height: f64,
    min_w: f64,
    min_h: f64,
    max_w: f64,
    max_h: f64,
    resizable: bool,
    focusable: bool,
}

fn spec(kind: &str) -> Spec {
    if kind == "main" {
        Spec { width: 360.0, height: 44.0, min_w: 200.0, min_h: 32.0, max_w: 900.0, max_h: 120.0, resizable: false, focusable: true }
    } else {
        Spec { width: 528.0, height: 380.0, min_w: 380.0, min_h: 220.0, max_w: 900.0, max_h: 800.0, resizable: true, focusable: true }
    }
}

/// The app's own page: tauri://localhost (macOS, Linux), http(s)://tauri.localhost (Windows), the dev server.
pub fn is_app_url(url: &tauri::Url) -> bool {
    match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        "http" | "https" => url.host_str() == Some("tauri.localhost") || (cfg!(debug_assertions) && url.host_str() == Some("localhost") && url.port() == Some(5176)),
        _ => false,
    }
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi.max(lo))
}

#[derive(Default)]
struct State {
    stealth: bool,
    restore_set: Option<Vec<String>>,
    panel_tab: String,
    panel_extra: f64,
    drag_origin: Option<(f64, f64)>,
    quitting: bool,
    /// Windows whose page hasn't loaded yet, and the reveal waiting for it, if any: Some(background) (Electron's ready-to-show).
    loading: std::collections::HashMap<String, Option<bool>>,
}

pub struct WindowManager {
    app: AppHandle,
    bridge: String,
    state: Mutex<State>,
    pub events: Events,
}

/// (x, y, width, height) in logical pixels.
type Rect = (f64, f64, f64, f64);

impl WindowManager {
    pub fn new(app: AppHandle, bridge: String) -> WindowManager {
        WindowManager { app, bridge, state: Mutex::new(State { stealth: true, panel_tab: "answers".into(), ..Default::default() }), events: Events::default() }
    }

    pub fn get(&self, kind: &str) -> Option<WebviewWindow> {
        self.app.get_webview_window(kind)
    }

    pub fn kind_of(label: &str) -> Option<&'static str> {
        KINDS.iter().copied().find(|k| *k == label)
    }

    pub fn is_visible(&self, kind: &str) -> bool {
        self.get(kind).and_then(|w| w.is_visible().ok()).unwrap_or(false)
    }

    pub fn state(&self) -> Value {
        json!({ "chat": self.is_visible("chat"), "panelTab": self.state.lock().unwrap().panel_tab })
    }

    pub fn set_quitting(&self) {
        self.state.lock().unwrap().quitting = true;
    }

    pub fn set_stealth(&self, enabled: bool) {
        self.state.lock().unwrap().stealth = enabled;
        for k in KINDS {
            if let Some(w) = self.get(k) {
                let _ = w.set_content_protected(enabled);
                #[cfg(target_os = "macos")]
                let _ = w.set_visible_on_all_workspaces(true);
            }
        }
    }

    fn rect(w: &WebviewWindow) -> Rect {
        let scale = w.scale_factor().unwrap_or(1.0);
        let p = w.outer_position().map(|p| p.to_logical::<f64>(scale)).unwrap_or(LogicalPosition::new(0.0, 0.0));
        let s = w.outer_size().map(|s| s.to_logical::<f64>(scale)).unwrap_or(LogicalSize::new(0.0, 0.0));
        (p.x, p.y, s.width, s.height)
    }

    /// The work area (logical) of the display the toolbar is on, else the primary display.
    fn work_area(&self) -> Rect {
        let monitor = self.get("main").and_then(|w| w.current_monitor().ok().flatten()).or_else(|| self.app.primary_monitor().ok().flatten());
        match monitor {
            Some(m) => {
                let scale = m.scale_factor();
                let a = m.work_area();
                (a.position.x as f64 / scale, a.position.y as f64 / scale, a.size.width as f64 / scale, a.size.height as f64 / scale)
            }
            None => (0.0, 0.0, 1920.0, 1080.0),
        }
    }

    pub fn show_panel(&self, tab: &str, background: bool) {
        self.state.lock().unwrap().panel_tab = tab.into();
        self.send("chat", "panel:tab", json!(tab));
        self.show("chat", background);
        self.emit_state();
    }

    /// Toolbar buttons: open the panel on a tab, or close it when that tab is already showing.
    pub fn toggle_panel(&self, tab: &str) {
        let (restoring, current) = {
            let s = self.state.lock().unwrap();
            (s.restore_set.is_some(), s.panel_tab.clone())
        };
        if !restoring && self.is_visible("chat") && current == tab {
            self.hide("chat");
        } else {
            self.show_panel(tab, false);
        }
    }

    pub fn set_panel_tab(&self, tab: &str) {
        self.state.lock().unwrap().panel_tab = tab.into();
        self.emit_state();
    }

    /// Widens or narrows the panel for the suggestions rail, keeping it centered under the toolbar.
    pub fn set_panel_extra(&self, px: f64) {
        let delta = {
            let mut s = self.state.lock().unwrap();
            let d = px - s.panel_extra;
            s.panel_extra = px;
            d
        };
        if delta == 0.0 {
            return;
        }
        let Some(w) = self.get("chat") else { return };
        let sp = spec("chat");
        let _ = w.set_min_size(Some(LogicalSize::new(sp.min_w + px, sp.min_h)));
        let _ = w.set_max_size(Some(LogicalSize::new(sp.max_w + px, sp.max_h)));
        let (x, y, width, height) = Self::rect(&w);
        let _ = w.set_size(LogicalSize::new(width + delta, height));
        let _ = w.set_position(LogicalPosition::new(x - (delta / 2.0).round(), y));
        if self.is_visible("chat") {
            self.layout_children();
        }
    }

    /// Creates a window without showing it.
    pub fn ensure(&self, kind: &str) {
        if self.get(kind).is_none() {
            let pos = self.position_for(kind);
            let _ = self.create(kind, pos);
        }
    }

    /// Creates and shows the toolbar, centered near the top of the primary display.
    pub fn create_main(&self) {
        if self.get("main").is_some() {
            return;
        }
        let sp = spec("main");
        let a = self.work_area();
        match self.create("main", ((a.0 + (a.2 - sp.width) / 2.0).round(), a.1 + MAIN_TOP_MARGIN)) {
            Ok(_) => self.reveal("main", false),
            Err(e) => crate::error!("windows", "creating the toolbar failed: {e}"),
        }
    }

    /// While everything is hidden, a background request (an auto-answer) never pops a lone window back: it is
    /// queued for when the user unhides. An explicit request brings the whole set back first.
    pub fn show(&self, kind: &str, background: bool) {
        if kind != "main" {
            let restoring = {
                let mut s = self.state.lock().unwrap();
                match s.restore_set.as_mut() {
                    Some(set) if background => {
                        if !set.iter().any(|k| k == kind) {
                            set.push(kind.into());
                        }
                        return;
                    }
                    Some(_) => true,
                    None => false,
                }
            };
            if restoring {
                self.show_all();
            }
        }
        if self.get(kind).is_none() {
            let pos = self.position_for(kind);
            if let Err(e) = self.create(kind, pos) {
                crate::error!("windows", "creating {kind} failed: {e}");
            }
        }
        self.reveal(kind, background);
    }

    pub fn hide(&self, kind: &str) {
        if let Some(w) = self.get(kind) {
            hide_window(&w);
        }
        if kind != "main" {
            self.layout_children();
        }
        self.emit_state();
    }

    pub fn toggle(&self, kind: &str) -> bool {
        if self.state.lock().unwrap().restore_set.is_none() && self.is_visible(kind) {
            self.hide(kind);
            false
        } else {
            self.show(kind, false);
            true
        }
    }

    pub fn toggle_all(&self) {
        if self.is_visible("main") {
            self.hide_all()
        } else {
            self.show_all()
        }
    }

    pub fn hide_all(&self) {
        let visible: Vec<String> = KINDS.iter().filter(|k| **k != "main" && self.is_visible(k)).map(|k| k.to_string()).collect();
        self.state.lock().unwrap().restore_set = Some(visible);
        for k in KINDS {
            if let Some(w) = self.get(k) {
                hide_window(&w);
            }
        }
        self.emit_state();
    }

    pub fn show_all(&self) {
        let restore = self.state.lock().unwrap().restore_set.take().unwrap_or_default();
        self.show("main", false);
        for k in restore {
            self.show(&k, false);
        }
    }

    pub fn move_main(&self, dx: f64, dy: f64) {
        let Some(w) = self.get("main") else { return };
        let (x, y, width, height) = Self::rect(&w);
        let a = self.work_area();
        let _ = w.set_position(LogicalPosition::new(clamp(x + dx * MOVE_STEP, a.0, a.0 + a.2 - width), clamp(y + dy * MOVE_STEP, a.1, a.1 + a.3 - height)));
        self.layout_children();
    }

    /// Dragging the panel's header moves the toolbar (the panel follows): offsets from where the drag started.
    pub fn drag_main(&self, phase: &str, dx: f64, dy: f64) {
        let Some(w) = self.get("main") else { return };
        match phase {
            "start" => {
                let (x, y, _, _) = Self::rect(&w);
                self.state.lock().unwrap().drag_origin = Some((x, y));
            }
            "move" => {
                let Some((x, y)) = self.state.lock().unwrap().drag_origin else { return };
                let _ = w.set_position(LogicalPosition::new((x + dx).round(), (y + dy).round()));
                self.layout_children();
            }
            _ => self.state.lock().unwrap().drag_origin = None,
        }
    }

    pub fn center_main(&self) {
        self.create_main();
        if let Some(w) = self.get("main") {
            let (_, _, width, _) = Self::rect(&w);
            let a = self.work_area();
            let _ = w.set_position(LogicalPosition::new((a.0 + (a.2 - width) / 2.0).round(), a.1 + MAIN_TOP_MARGIN));
        }
        if self.state.lock().unwrap().restore_set.is_some() {
            self.show_all();
        } else {
            self.show("main", false);
        }
        self.layout_children();
    }

    /// Resizes a window to its content, within its bounds.
    pub fn fit(&self, kind: &str, width: f64, height: f64) {
        let Some(w) = self.get(kind) else { return };
        let sp = spec(kind);
        let extra = if kind == "chat" { self.state.lock().unwrap().panel_extra } else { 0.0 };
        let nw = clamp(width.ceil(), sp.min_w + extra, sp.max_w + extra);
        let nh = clamp(height.ceil(), sp.min_h, sp.max_h);
        let (x, y, cw, ch) = Self::rect(&w);
        if (cw - nw).abs() < 2.0 && (ch - nh).abs() < 2.0 {
            return;
        }
        let _ = w.set_size(LogicalSize::new(nw, nh));
        if kind == "main" {
            // Keep the toolbar centered on its own midpoint while it grows or shrinks.
            let _ = w.set_position(LogicalPosition::new((x + (cw - nw) / 2.0).round(), y));
            self.layout_children();
        }
    }

    /// Hides every window for a screen capture when they are not protected; returns how to bring them back:
    /// each window that was visible, and whether it had focus.
    pub fn hide_for_capture(&self) -> Vec<(String, bool)> {
        if self.state.lock().unwrap().stealth {
            return vec![];
        }
        let visible: Vec<(String, bool)> = KINDS
            .iter()
            .filter(|k| self.is_visible(k))
            .map(|k| (k.to_string(), self.get(k).and_then(|w| w.is_focused().ok()).unwrap_or(false)))
            .collect();
        for (k, _) in &visible {
            if let Some(w) = self.get(k) {
                hide_window(&w);
            }
        }
        visible
    }

    /// Only the window that had focus gets it back: a capture started from the hover must leave the meeting app focused.
    pub fn restore_after_capture(&self, visible: Vec<(String, bool)>) {
        for (k, focused) in visible {
            if let Some(w) = self.get(&k) {
                show_window(&w, !focused);
            }
        }
    }

    pub fn broadcast(&self, channel: &str, payload: Value) {
        let _ = self.app.emit(channel, payload);
    }

    pub fn send(&self, kind: &str, channel: &str, payload: Value) {
        let _ = self.app.emit_to(kind, channel, payload);
    }

    fn create(&self, kind: &str, at: (f64, f64)) -> tauri::Result<WebviewWindow> {
        let sp = spec(kind);
        let (extra, stealth) = {
            let s = self.state.lock().unwrap();
            (if kind == "chat" { s.panel_extra } else { 0.0 }, s.stealth)
        };
        let mut init = format!("if (!location.hash) history.replaceState(null, '', '#{kind}');\n{}", self.bridge);
        // macOS' web view doesn't run CSS transitions in a window that isn't the key window (the overlay rarely is):
        // a tab highlight stayed on the old tab. The colour fades are dropped there; the change itself is instant.
        if cfg!(target_os = "macos") {
            init.push_str("\ndocument.addEventListener('DOMContentLoaded', () => { const s = document.createElement('style'); s.textContent = '*, *::before, *::after { transition: none !important; }'; document.head.appendChild(s) });");
        }
        let w = WebviewWindowBuilder::new(&self.app, kind, WebviewUrl::App("index.html".into()))
            .title("Meetingly")
            .inner_size(sp.width + extra, sp.height)
            .min_inner_size(sp.min_w + extra, sp.min_h)
            .max_inner_size(sp.max_w + extra, sp.max_h)
            .position(at.0, at.1)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(sp.resizable)
            .always_on_top(true)
            .visible_on_all_workspaces(true)
            .skip_taskbar(true)
            .content_protected(stealth)
            .focused(false)
            .focusable(sp.focusable)
            .visible(false)
            .initialization_script(init)
            // Electron's backgroundThrottling: false. The overlay never becomes the key window, and macOS' web view
            // then paused CSS transitions in it (the tab highlight stayed on the old tab). Also keeps timers running.
            .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled)
            // Never navigate away from the app's own page or open other windows (Electron: will-navigate and
            // setWindowOpenHandler denied): a remote page must never get the app's window.api.
            .on_navigation(|url| is_app_url(url))
            .on_new_window(|_url, _features| tauri::webview::NewWindowResponse::Deny)
            .build()?;
        self.state.lock().unwrap().loading.insert(kind.to_string(), None);
        if kind == "main" {
            let app = self.app.clone();
            w.on_window_event(move |e| match e {
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    let wm = app.state::<std::sync::Arc<WindowManager>>();
                    if !wm.state.lock().unwrap().quitting {
                        api.prevent_close();
                        wm.hide_all();
                    }
                }
                tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => {
                    if let Some(wm) = app.try_state::<std::sync::Arc<WindowManager>>() {
                        wm.layout_children();
                    }
                }
                _ => {}
            });
        }
        Ok(w)
    }

    /// The window's page asked for something: it has loaded. A reveal that waited for it happens now.
    pub fn page_loaded(&self, kind: &str) {
        let waiting = self.state.lock().unwrap().loading.remove(kind);
        if let Some(Some(background)) = waiting {
            self.reveal(kind, background);
        }
    }

    /// A background reveal shows the window without taking focus (a hover capture leaves the meeting app focused).
    fn reveal(&self, kind: &str, background: bool) {
        // Shown once its page has loaded (as Electron's ready-to-show): shown earlier, a new window could end up
        // hidden again by its own creation finishing after the show. At most 3 s of waiting.
        {
            let mut st = self.state.lock().unwrap();
            if let Some(waiting) = st.loading.get_mut(kind) {
                if let Some(bg) = waiting {
                    // Two reveals wait for the same page: an explicit one wins, so the window still gets focus.
                    *bg &= background;
                } else {
                    *waiting = Some(background);
                    let app = self.app.clone();
                    let k = kind.to_string();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(3));
                        if let Some(wm) = app.try_state::<std::sync::Arc<WindowManager>>() {
                            wm.page_loaded(&k);
                        }
                    });
                }
                return;
            }
        }
        let Some(w) = self.get(kind) else { return };
        if kind != "main" {
            let (x, y) = self.position_for(kind);
            let _ = w.set_position(LogicalPosition::new(x, y));
        }
        show_window(&w, background);
        // The panel takes focus unless shown in the background; the toolbar never does (it must not take the
        // keyboard from the meeting app).
        if kind != "main" && !background {
            let _ = w.set_focus();
        }
        if kind != "main" {
            self.layout_children();
        }
        self.emit_state();
    }

    /// Where a child window belongs relative to the toolbar, clamped to the screen.
    fn position_for(&self, kind: &str) -> (f64, f64) {
        let sp = spec(kind);
        let a = self.work_area();
        let main = self.get("main");
        if kind == "main" || main.is_none() {
            return ((a.0 + (a.2 - sp.width) / 2.0).round(), a.1 + MAIN_TOP_MARGIN);
        }
        let m = Self::rect(&main.unwrap());
        let extra = self.state.lock().unwrap().panel_extra;
        let (w, h) = match self.get(kind) {
            Some(win) => {
                let r = Self::rect(&win);
                (r.2, r.3)
            }
            None => (sp.width + extra, sp.height),
        };
        // The panel: attached, centered under the toolbar with only a hairline seam.
        let x = m.0 + (m.2 - w) / 2.0;
        let y = m.1 + m.3 - PANEL_OVERLAP;
        (clamp(x, a.0, a.0 + a.2 - w).round(), clamp(y, a.1, a.1 + a.3 - h).round())
    }

    fn layout_children(&self) {
        if let Some(w) = self.get("chat") {
            if w.is_visible().unwrap_or(false) {
                let (x, y) = self.position_for("chat");
                let r = Self::rect(&w);
                if (r.0 - x).abs() >= 1.0 || (r.1 - y).abs() >= 1.0 {
                    let _ = w.set_position(LogicalPosition::new(x, y));
                }
            }
        }
    }

    fn emit_state(&self) {
        self.events.emit("state", &self.state());
    }
}

/// Shows a window; in the background it does not take focus.
///
/// Windows: tao's show() uses SW_SHOW once a window has been shown before, which activates it even with
/// WS_EX_NOACTIVATE (tested), so a background show calls SW_SHOWNOACTIVATE itself. tao's VISIBLE flag then stays
/// unset; hide_window() hides natively as well, so hiding never depends on that flag.
/// macOS and Linux: show() makes the window key (makeKeyAndOrderFront) or presents it, so the window is made
/// unfocusable for the show and focusable again right after; the calls run in order on the main thread.
fn show_window(w: &WebviewWindow, background: bool) {
    if !background {
        let _ = w.show();
        return;
    }
    #[cfg(windows)]
    {
        use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE}};
        if let Ok(h) = w.hwnd() {
            unsafe {
                let _ = ShowWindow(HWND(h.0), SW_SHOWNOACTIVATE);
            }
            return;
        }
        let _ = w.show();
    }
    #[cfg(not(windows))]
    show_without_focus(w);
}

#[cfg_attr(windows, allow(dead_code))]
fn show_without_focus(w: &WebviewWindow) {
    let _ = w.set_focusable(false);
    let _ = w.show();
    let _ = w.set_focusable(true);
}

/// Hides a window. On Windows also natively: after a background show tao still thinks the window is hidden, and
/// its hide() sends SW_HIDE only when its own flag changes.
fn hide_window(w: &WebviewWindow) {
    let _ = w.hide();
    #[cfg(windows)]
    if let Ok(h) = w.hwnd() {
        use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::{ShowWindow, SW_HIDE}};
        unsafe {
            let _ = ShowWindow(HWND(h.0), SW_HIDE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_app_url;

    #[test]
    fn only_the_apps_own_page_may_load() {
        let ok = |u: &str| is_app_url(&u.parse().unwrap());
        assert!(ok("http://tauri.localhost/index.html#chat"));
        assert!(ok("tauri://localhost/index.html"));
        assert!(!ok("https://example.com/"));
        assert!(!ok("http://tauri.localhost.evil.com/"));
        assert!(!ok("file:///C:/Windows/"));
    }
}

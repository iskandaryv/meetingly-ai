//! Step 1 spike: do Tauri's overlay windows behave like the Electron ones? Answers the interface's startup calls
//! with defaults, shows both windows, then prints what Windows reports about them (MEETINGLY_SPIKE=1 exits after).

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewWindow};

const DEFAULT_SETTINGS: &str = include_str!("../spike/default-settings.json");

#[derive(Default)]
pub struct State {
    /// What each window's page reported once rendered: kind and element count.
    rendered: Mutex<BTreeMap<String, Value>>,
    unhandled: Mutex<Vec<String>>,
}

pub fn handle(app: &AppHandle, window: &WebviewWindow, channel: &str, args: Vec<Value>) -> Result<Value, String> {
    let state = app.state::<State>();
    Ok(match channel {
        "settings:get" => serde_json::from_str(DEFAULT_SETTINGS).map_err(|e| e.to_string())?,
        "session:state" => json!({ "status": "idle", "startedAt": null, "notice": null, "connected": false, "audioSource": "both", "audioDeviceId": "" }),
        "windows:state" => json!({ "chat": true, "panelTab": "chat" }),
        "plan:state" => json!({ "status": "signed-out" }),
        "cloud:state" => json!({ "status": "off" }),
        "suggestions:state" => json!({ "topic": "", "items": [], "updating": false }),
        "chat:history" => json!([]),
        "ownkey:pending" => json!(false),
        "spike:rendered" => {
            state.rendered.lock().unwrap().insert(window.label().to_string(), args.into_iter().next().unwrap_or(Value::Null));
            Value::Null
        }
        "app:log" => {
            eprintln!("[renderer:{}] {}", window.label(), args.first().cloned().unwrap_or(Value::Null));
            Value::Null
        }
        other => {
            state.unhandled.lock().unwrap().push(format!("{}:{}", window.label(), other));
            Value::Null
        }
    })
}

pub fn start(app: AppHandle, windows: Vec<WebviewWindow>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3)); // let both pages load
        let before = native::foreground();
        for w in &windows {
            let _ = w.show();
        }
        std::thread::sleep(Duration::from_millis(800));
        let after_first_show = native::foreground();
        for w in &windows {
            let _ = w.hide();
        }
        std::thread::sleep(Duration::from_millis(500));
        for w in &windows {
            let _ = w.show();
        }
        std::thread::sleep(Duration::from_millis(800));
        let after_second_show = native::foreground();
        for w in &windows {
            let _ = w.eval("window.api.invoke('spike:rendered', { kind: document.body.dataset.window || null, elements: document.querySelectorAll('*').length, background: getComputedStyle(document.body).backgroundColor })");
        }
        std::thread::sleep(Duration::from_millis(1500));

        let state = app.state::<State>();
        let ours: Vec<isize> = windows.iter().map(native::hwnd).collect();
        let report = json!({
            "focus": {
                "foregroundBefore": before,
                "stolenByFirstShow": ours.contains(&after_first_show),
                "stolenByShowAfterHide": ours.contains(&after_second_show),
            },
            "windows": windows.iter().map(|w| (w.label().to_string(), native::describe(w))).collect::<BTreeMap<_, _>>(),
            "rendered": state.rendered.lock().unwrap().clone(),
            "unhandledChannels": state.unhandled.lock().unwrap().clone(),
        });
        println!("SPIKE_REPORT {}", report);
        if std::env::var("MEETINGLY_SPIKE").is_ok() {
            app.exit(0);
        }
    });
}

#[cfg(windows)]
mod native {
    use serde_json::{json, Value};
    use tauri::WebviewWindow;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowDisplayAffinity, GetWindowLongPtrW, IsWindowVisible, GWL_EXSTYLE, WS_EX_APPWINDOW,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    };

    pub fn hwnd(w: &WebviewWindow) -> isize {
        w.hwnd().map(|h| h.0 as isize).unwrap_or(0)
    }

    pub fn foreground() -> isize {
        unsafe { GetForegroundWindow().0 as isize }
    }

    pub fn describe(w: &WebviewWindow) -> Value {
        let h = HWND(hwnd(w) as *mut core::ffi::c_void);
        let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
        let mut affinity = 0u32;
        let _ = unsafe { GetWindowDisplayAffinity(h, &mut affinity) };
        json!({
            "visible": unsafe { IsWindowVisible(h) }.as_bool(),
            "topmost": ex & WS_EX_TOPMOST.0 != 0,
            // A tool window without WS_EX_APPWINDOW has no taskbar button and no Alt+Tab entry.
            "toolWindow": ex & WS_EX_TOOLWINDOW.0 != 0,
            "appWindow": ex & WS_EX_APPWINDOW.0 != 0,
            "noActivate": ex & WS_EX_NOACTIVATE.0 != 0,
            "layered": ex & WS_EX_LAYERED.0 != 0,
            "noRedirectionBitmap": ex & WS_EX_NOREDIRECTIONBITMAP.0 != 0,
            // 0x11 = WDA_EXCLUDEFROMCAPTURE: invisible to screen sharing and recording.
            "displayAffinity": format!("0x{affinity:x}"),
            "hiddenFromCapture": affinity == 0x11,
        })
    }
}

#[cfg(not(windows))]
mod native {
    use serde_json::{json, Value};
    use tauri::WebviewWindow;
    pub fn hwnd(_: &WebviewWindow) -> isize {
        0
    }
    pub fn foreground() -> isize {
        0
    }
    pub fn describe(w: &WebviewWindow) -> Value {
        json!({ "visible": w.is_visible().unwrap_or(false) })
    }
}

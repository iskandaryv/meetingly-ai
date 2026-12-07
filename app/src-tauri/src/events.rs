//! A small event emitter (the Node EventEmitter the services used): named events with JSON payloads. The app
//! wiring subscribes and forwards what the windows need; listeners run on the emitting thread.

use serde_json::Value;
use std::sync::{Arc, Mutex};

type Listener = Arc<dyn Fn(&Value) + Send + Sync>;

#[derive(Default)]
pub struct Events {
    listeners: Mutex<Vec<(String, Listener)>>,
}

impl Events {
    pub fn on(&self, name: &str, f: impl Fn(&Value) + Send + Sync + 'static) {
        self.listeners.lock().unwrap().push((name.to_string(), Arc::new(f)));
    }

    pub fn emit(&self, name: &str, payload: &Value) {
        // Copied out first: a listener may subscribe or emit again.
        let matching: Vec<Listener> = self.listeners.lock().unwrap().iter().filter(|(n, _)| n == name).map(|(_, l)| l.clone()).collect();
        for l in matching {
            l(payload);
        }
    }
}

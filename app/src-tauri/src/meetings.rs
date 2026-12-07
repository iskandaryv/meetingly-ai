//! Meetings persisted as one JSON array, newest first (port of electron/services/meetings.ts; same file,
//! <userData>/meetings.json). Records are typed where the app reads them and keep any other field as it was.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    pub text: String,
    #[serde(default)]
    pub timestamp: f64,
    #[serde(default)]
    pub confidence: f64,
    #[serde(default)]
    pub speaker: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_id: Option<String>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub start_time: f64,
    #[serde(default)]
    pub end_time: f64,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub transcript: Vec<Segment>,
    #[serde(default)]
    pub full_transcript_text: String,
    #[serde(default)]
    pub language: String,
    /// "processing" | "completed" | "failed"
    #[serde(default)]
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_only: Option<bool>,
    #[serde(default)]
    pub created_at: f64,
    #[serde(default)]
    pub updated_at: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Meeting {
    pub fn is_local_only(&self) -> bool {
        self.local_only == Some(true)
    }
}

pub fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

type Listener = Arc<dyn Fn(bool) + Send + Sync>;

/// Events: listeners get `quiet` (true for sync's own writes, which windows still refresh on but sync ignores).
pub struct MeetingStore {
    file: PathBuf,
    cache: Mutex<Option<Vec<Meeting>>>,
    listeners: Mutex<Vec<Listener>>,
}

impl MeetingStore {
    pub fn new(file: PathBuf) -> MeetingStore {
        MeetingStore { file, cache: Mutex::new(None), listeners: Default::default() }
    }

    pub fn on_changed(&self, listener: impl Fn(bool) + Send + Sync + 'static) {
        self.listeners.lock().unwrap().push(Arc::new(listener));
    }

    fn with_all<R>(&self, f: impl FnOnce(&mut Vec<Meeting>) -> R) -> R {
        let mut cache = self.cache.lock().unwrap();
        if cache.is_none() {
            let loaded = match std::fs::read_to_string(&self.file) {
                Ok(text) => match serde_json::from_str::<Vec<Value>>(&text) {
                    // One unreadable record must not cost the rest.
                    Ok(list) => list.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect(),
                    Err(e) => {
                        crate::error!("meetings", "failed to read store: {e}");
                        vec![]
                    }
                },
                Err(_) => vec![],
            };
            *cache = Some(loaded);
        }
        f(cache.as_mut().unwrap())
    }

    pub fn list(&self) -> Vec<Meeting> {
        self.with_all(|all| all.clone())
    }

    pub fn get(&self, id: &str) -> Option<Meeting> {
        self.with_all(|all| all.iter().find(|m| m.id == id).cloned())
    }

    /// `quiet` writes without bumping updatedAt and is ignored by sync (used by sync itself to avoid echo loops).
    pub fn save(&self, meeting: Meeting, quiet: bool) {
        self.with_all(|all| {
            let mut stamped = meeting;
            if !quiet {
                stamped.updated_at = now_ms();
            }
            match all.iter().position(|m| m.id == stamped.id) {
                Some(i) => all[i] = stamped,
                None => all.insert(0, stamped),
            }
            all.sort_by(|a, b| b.start_time.partial_cmp(&a.start_time).unwrap_or(std::cmp::Ordering::Equal));
            self.persist(all);
        });
        self.emit(quiet);
    }

    /// Changes a stored meeting in place, if it still exists (reads the current copy, never a stale one).
    pub fn update(&self, id: &str, quiet: bool, f: impl FnOnce(&mut Meeting)) -> Option<Meeting> {
        let mut current = self.get(id)?;
        f(&mut current);
        self.save(current.clone(), quiet);
        self.get(id)
    }

    pub fn delete(&self, id: &str) -> bool {
        let removed = self.with_all(|all| {
            let before = all.len();
            all.retain(|m| m.id != id);
            let removed = all.len() != before;
            if removed {
                self.persist(all);
            }
            removed
        });
        if removed {
            self.emit(false);
        }
        removed
    }

    fn persist(&self, all: &[Meeting]) {
        let result = (|| -> std::io::Result<()> {
            if let Some(dir) = self.file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = self.file.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_string_pretty(all).unwrap_or_else(|_| "[]".into()))?;
            std::fs::rename(&tmp, &self.file)
        })();
        if let Err(e) = result {
            crate::error!("meetings", "failed to write store: {e}");
        }
    }

    fn emit(&self, quiet: bool) {
        let listeners: Vec<Listener> = self.listeners.lock().unwrap().clone();
        for l in listeners {
            l(quiet);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_newest_first_stamps_updates_and_keeps_unknown_fields() {
        let dir = std::env::temp_dir().join(format!("meetingly-meetings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("meetings.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, r#"[{"id":"a","startTime":1,"status":"completed","futureField":42},{"bad":true}]"#).unwrap();
        let store = MeetingStore::new(file.clone());
        assert_eq!(store.list().len(), 1);
        store.save(Meeting { id: "b".into(), start_time: 5.0, status: "processing".into(), ..Default::default() }, false);
        let list = store.list();
        assert_eq!(list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["b", "a"]);
        assert!(list[0].updated_at > 0.0);
        store.update("a", true, |m| m.status = "failed".into());
        let reread = MeetingStore::new(file).get("a").unwrap();
        assert_eq!(reread.status, "failed");
        assert_eq!(reread.extra["futureField"], 42);
        assert!(store.delete("b") && !store.delete("b"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

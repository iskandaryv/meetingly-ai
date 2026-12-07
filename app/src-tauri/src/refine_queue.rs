//! Finished utterances waiting for their second pass (port of electron/services/refineQueue.ts). Holds each one
//! until the refine model has written it again, then hands on the better text (or the live model's, when the second
//! pass fails, comes back empty or takes longer than the timeout). Utterances leave in the order they came.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct FinalText {
    pub channel: u8,
    pub text: String,
    pub speech_final: bool,
}

type Emit = Arc<dyn Fn(FinalText, bool) + Send + Sync>;

pub struct RefineQueue {
    waiting: Mutex<(BTreeMap<u32, FinalText>, u32)>,
    emit: Emit,
    timeout: Duration,
    max_waiting: usize,
}

impl RefineQueue {
    pub fn new(emit: Emit) -> Arc<RefineQueue> {
        Self::with(emit, Duration::from_millis(8000), 4)
    }

    pub fn with(emit: Emit, timeout: Duration, max_waiting: usize) -> Arc<RefineQueue> {
        Arc::new(RefineQueue { waiting: Mutex::new((BTreeMap::new(), 1)), emit, timeout, max_waiting })
    }

    /// Starts waiting for an utterance; returns the id its second pass reports back with.
    pub fn hold(self: &Arc<Self>, final_text: FinalText) -> u32 {
        loop {
            let oldest = {
                let w = self.waiting.lock().unwrap();
                if w.0.len() < self.max_waiting {
                    break;
                }
                *w.0.keys().next().unwrap()
            };
            self.release(oldest, None);
        }
        let id = {
            let mut w = self.waiting.lock().unwrap();
            let id = w.1;
            w.1 += 1;
            w.0.insert(id, final_text);
            id
        };
        let me = self.clone();
        let timeout = self.timeout;
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                tokio::time::sleep(timeout).await;
                me.release(id, None);
            });
        }
        id
    }

    /// The second pass for `id` is done (`text` empty when it failed). Unknown ids (timed out) are ignored.
    pub fn resolve(&self, id: u32, text: &str) {
        let t = text.trim();
        self.release(id, if t.is_empty() { None } else { Some(t.to_string()) });
    }

    /// Text still waiting on a channel, oldest first: shown in front of that channel's live words meanwhile.
    pub fn waiting_text(&self, channel: u8) -> String {
        self.waiting.lock().unwrap().0.values().filter(|f| f.channel == channel).map(|f| f.text.clone()).collect::<Vec<_>>().join(" ")
    }

    pub fn size(&self) -> usize {
        self.waiting.lock().unwrap().0.len()
    }

    /// Everything waiting goes on now, as the live model wrote it.
    pub fn flush(&self) {
        let ids: Vec<u32> = self.waiting.lock().unwrap().0.keys().copied().collect();
        for id in ids {
            self.release(id, None);
        }
    }

    fn release(&self, id: u32, text: Option<String>) {
        let channel = match self.waiting.lock().unwrap().0.get(&id) {
            Some(f) => f.channel,
            None => return,
        };
        // Older utterances on the same channel go first, so a channel's lines never swap places.
        let older: Vec<u32> = self.waiting.lock().unwrap().0.iter().filter(|(k, f)| **k < id && f.channel == channel).map(|(k, _)| *k).collect();
        for o in older {
            self.release(o, None);
        }
        let Some(f) = self.waiting.lock().unwrap().0.remove(&id) else { return };
        match text {
            Some(t) => (self.emit)(FinalText { text: t, ..f }, true),
            None => (self.emit)(f, false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(timeout_ms: u64) -> (Arc<RefineQueue>, Arc<Mutex<Vec<(String, bool)>>>) {
        let out = Arc::new(Mutex::new(vec![]));
        let sink = out.clone();
        let q = RefineQueue::with(Arc::new(move |f: FinalText, refined| sink.lock().unwrap().push((f.text, refined))), Duration::from_millis(timeout_ms), 2);
        (q, out)
    }

    fn fin(channel: u8, text: &str) -> FinalText {
        FinalText { channel, text: text.into(), speech_final: true }
    }

    #[tokio::test]
    async fn keeps_order_per_channel_and_uses_the_better_text() {
        let (q, out) = queue(5000);
        let a = q.hold(fin(1, "helo"));
        let b = q.hold(fin(1, "wrld"));
        assert_eq!(q.waiting_text(1), "helo wrld");
        q.resolve(b, "world");
        assert_eq!(*out.lock().unwrap(), vec![("helo".to_string(), false), ("world".to_string(), true)]);
        q.resolve(a, "hello"); // already gone on: ignored
        assert_eq!(out.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn too_many_waiting_or_too_slow_go_on_as_they_are() {
        let (q, out) = queue(30);
        q.hold(fin(0, "one"));
        q.hold(fin(1, "two"));
        q.hold(fin(1, "three")); // the oldest goes on
        assert_eq!(out.lock().unwrap()[0], ("one".to_string(), false));
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(q.size(), 0);
        assert_eq!(out.lock().unwrap().len(), 3);
    }
}

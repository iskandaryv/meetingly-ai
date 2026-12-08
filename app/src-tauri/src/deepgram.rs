//! Cloud transcription (port of electron/services/deepgram.ts): one live socket through the relay, which holds the
//! Deepgram key. No reconnect logic here; the recording session decides whether to open a new one when this closes.

use crate::i18n::{t, tv};
use crate::llm::{relay_ws_url, APP_TOKEN};
use crate::transcription::{SocketEvent, SocketSink, TranscriptEvent, TranscriptionSocket};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as WsMessage;

const KEEP_ALIVE: Duration = Duration::from_secs(8);
const OPEN_TIMEOUT: Duration = Duration::from_secs(15);

/// A transcript event from a Deepgram `Results` message (relayed verbatim).
pub fn parse_deepgram_message(raw: &str) -> Option<TranscriptEvent> {
    let msg: Value = serde_json::from_str(raw).ok()?;
    if msg["type"] != "Results" {
        return None;
    }
    let alt = &msg["channel"]["alternatives"][0];
    let text = alt["transcript"].as_str().unwrap_or("").trim().to_string();
    if text.is_empty() {
        return None;
    }
    let speaker = alt["words"].as_array().and_then(|w| w.iter().find_map(|w| w["speaker"].as_i64()));
    Some(TranscriptEvent {
        text,
        is_final: msg["is_final"] == true,
        speech_final: msg["speech_final"] == true,
        confidence: alt["confidence"].as_f64().unwrap_or(0.0),
        speaker,
        channel: None,
    })
}

pub struct DeepgramSocket {
    device_id: String,
    headers: Vec<(String, String)>,
    language: String,
    sink: SocketSink,
    tx: Mutex<Option<mpsc::UnboundedSender<WsMessage>>>,
    open: Arc<AtomicBool>,
    closed_by_us: Arc<AtomicBool>,
}

impl DeepgramSocket {
    pub fn new(device_id: String, language: String, headers: Vec<(String, String)>, sink: SocketSink) -> Arc<DeepgramSocket> {
        Arc::new(DeepgramSocket { device_id, headers, language, sink, tx: Mutex::new(None), open: Arc::new(AtomicBool::new(false)), closed_by_us: Arc::new(AtomicBool::new(false)) })
    }
}

#[async_trait::async_trait]
impl TranscriptionSocket for Arc<DeepgramSocket> {
    fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    fn stereo(&self) -> bool {
        false
    }

    async fn connect(&self) -> Result<(), String> {
        let params = [
            ("language", self.language.as_str()),
            ("encoding", "linear16"),
            ("sample_rate", "16000"),
            ("channels", "1"),
            ("interim_results", "true"),
            ("punctuate", "true"),
            ("smart_format", "true"),
            ("endpointing", "300"),
            ("vad_events", "true"),
            ("diarize", "true"),
        ];
        let query: Vec<String> = params.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let url = format!("{}/v1/listen?{}", relay_ws_url(), query.join("&"));
        let mut req = url.into_client_request().map_err(|e| e.to_string())?;
        let h = req.headers_mut();
        h.insert("Authorization", format!("Bearer {APP_TOKEN}").parse().unwrap());
        h.insert("X-Device-Id", self.device_id.parse().map_err(|_| "bad device id")?);
        for (k, v) in &self.headers {
            if let (Ok(name), Ok(value)) = (reqwest::header::HeaderName::from_bytes(k.as_bytes()), v.parse()) {
                h.insert(name, value);
            }
        }
        let connected = tokio::time::timeout(OPEN_TIMEOUT, tokio_tungstenite::connect_async(req)).await;
        let (ws, _) = match connected {
            Err(_) => return Err(t("The transcription server did not answer in time.")),
            Ok(Err(tokio_tungstenite::tungstenite::Error::Http(res))) => {
                let status = res.status().as_u16();
                let err = match status {
                    401 => t("This build of Meetingly is no longer accepted by the server. Please update the app."),
                    429 => t("Daily transcription limit reached. Try again tomorrow."),
                    s => tv("Transcription server refused the connection (HTTP {status})", &[("status", s.to_string())]),
                };
                (self.sink)(SocketEvent::Error(err.clone()));
                return Err(err);
            }
            Ok(Err(e)) => {
                let err = match &e {
                    tokio_tungstenite::tungstenite::Error::Io(_) => t("Cannot reach the Meetingly server. Check your internet connection."),
                    other => other.to_string(),
                };
                (self.sink)(SocketEvent::Error(err.clone()));
                return Err(err);
            }
            Ok(Ok(pair)) => pair,
        };
        let (mut write, mut read) = ws.split();
        let (tx, mut rx) = mpsc::unbounded_channel::<WsMessage>();
        *self.tx.lock().unwrap() = Some(tx.clone());
        self.open.store(true, Ordering::SeqCst);
        // Writer: audio, keep-alives and the closing message, in order.
        tokio::spawn(async move {
            while let Some(m) = rx.recv().await {
                let closing = matches!(&m, WsMessage::Text(t) if t.contains("CloseStream"));
                if write.send(m).await.is_err() {
                    break;
                }
                if closing {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    let _ = write.close().await;
                    break;
                }
            }
        });
        let keep = tx.clone();
        let open = self.open.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(KEEP_ALIVE).await;
                if !open.load(Ordering::SeqCst) || keep.send(WsMessage::Text(r#"{"type":"KeepAlive"}"#.into())).is_err() {
                    break;
                }
            }
        });
        let sink = self.sink.clone();
        let open = self.open.clone();
        let by_us = self.closed_by_us.clone();
        tokio::spawn(async move {
            let mut code = 1006;
            let mut reason = String::new();
            while let Some(msg) = read.next().await {
                match msg {
                    Ok(WsMessage::Text(text)) => {
                        if let Some(e) = parse_deepgram_message(&text) {
                            sink(SocketEvent::Transcript(e));
                        }
                    }
                    Ok(WsMessage::Close(frame)) => {
                        if let Some(f) = frame {
                            code = u16::from(f.code) as i32;
                            reason = f.reason.to_string();
                        }
                        break;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        sink(SocketEvent::Error(e.to_string()));
                        break;
                    }
                }
            }
            open.store(false, Ordering::SeqCst);
            sink(SocketEvent::Close { code, reason, by_us: by_us.load(Ordering::SeqCst) });
        });
        Ok(())
    }

    fn send_audio(&self, pcm16: &[u8]) {
        if !self.is_open() {
            return;
        }
        if let Some(tx) = self.tx.lock().unwrap().as_ref() {
            let _ = tx.send(WsMessage::Binary(pcm16.to_vec().into()));
        }
    }

    fn close(&self) {
        self.closed_by_us.store(true, Ordering::SeqCst);
        if let Some(tx) = self.tx.lock().unwrap().take() {
            let _ = tx.send(WsMessage::Text(r#"{"type":"CloseStream"}"#.into()));
        }
        self.open.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_results_with_the_first_speaker() {
        let e = parse_deepgram_message(r#"{"type":"Results","is_final":true,"speech_final":false,"channel":{"alternatives":[{"transcript":" Hello there ","confidence":0.9,"words":[{"word":"hello"},{"word":"there","speaker":1}]}]}}"#).unwrap();
        assert_eq!((e.text.as_str(), e.is_final, e.speech_final, e.speaker), ("Hello there", true, false, Some(1)));
        assert!(parse_deepgram_message(r#"{"type":"Metadata"}"#).is_none());
        assert!(parse_deepgram_message(r#"{"type":"Results","channel":{"alternatives":[{"transcript":"  "}]}}"#).is_none());
    }
}

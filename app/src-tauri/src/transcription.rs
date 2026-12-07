//! What the recording session needs from a transcription engine (on-device or cloud), and the event it gets back.

use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptEvent {
    pub text: String,
    pub is_final: bool,
    /// The engine detected the end of an utterance (a pause).
    pub speech_final: bool,
    pub confidence: f64,
    pub speaker: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
}

pub enum SocketEvent {
    Transcript(TranscriptEvent),
    Error(String),
    /// Percent of the speech model downloaded (first use only).
    Progress(u8),
    Close { code: i32, reason: String, by_us: bool },
}

pub type SocketSink = Arc<dyn Fn(SocketEvent) + Send + Sync>;

#[async_trait::async_trait]
pub trait TranscriptionSocket: Send + Sync {
    fn is_open(&self) -> bool;
    /// Takes the capture's stereo stream (left = microphone, right = system audio) and transcribes each side.
    fn stereo(&self) -> bool;
    async fn connect(&self) -> Result<(), String>;
    fn send_audio(&self, pcm16: &[u8]);
    /// Hands on at once anything finished but still being worked on (on-device: utterances in their second pass).
    fn flush(&self) {}
    fn close(&self);
}

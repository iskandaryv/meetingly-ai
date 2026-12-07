//! Utterance bookkeeping (port of Segmenter in electron/asr-worker.ts, without the second pass yet). Audio is fed
//! to the model continuously in 160 ms blocks and the model's own output decides what speech is: an utterance ends
//! when its text stops growing, after 0.7 s if it ends a sentence and after 1.5 s otherwise. With `keep_audio`, each
//! final carries its utterance's audio for the second pass.

use super::engine::Engine;
use super::history::{utterance_window, AudioHistory};
use regex::Regex;
use std::sync::OnceLock;

pub const SAMPLE_RATE: f64 = 16_000.0;
const BLOCK_SAMPLES: usize = 2560; // 160 ms per model call
const END_AFTER_SENTENCE_MS: f64 = 700.0;
const END_SILENCE_MS: f64 = 1500.0;
const MAX_UTTERANCE_MS: f64 = 30_000.0;
const PARTIAL_EVERY_MS: f64 = 150.0;
/// Below this RMS a block is digital silence (an idle loopback channel) and is not fed to the model.
const SILENCE_RMS: f64 = 1e-4;
/// Audio kept per channel for the second pass: the longest utterance plus room for its pre-roll.
const HISTORY_MS: usize = 40_000;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Partial { channel: u8, text: String },
    Final { channel: u8, text: String, speech_final: bool, audio: Option<Vec<i16>> },
}

#[derive(Default, Debug, Clone, serde::Serialize)]
pub struct Stats {
    pub chunks: u64,
    pub feeds: u64,
    pub skipped: u64,
    pub utterances: u64,
}

pub struct Segmenter<E: Engine> {
    asr: E,
    channel: u8,
    block: Vec<f32>,
    audio_ms: f64,
    text: String,
    last_change_ms: f64,
    utterance_start_ms: f64,
    last_partial_ms: f64,
    history: Option<AudioHistory>,
    prev_end: usize,
    first_text: Option<usize>,
    pub stats: Stats,
}

fn sentence_done(text: &str) -> bool {
    static END: OnceLock<Regex> = OnceLock::new();
    END.get_or_init(|| Regex::new(r#"[.?!。？！]["')\]]?$"#).unwrap()).is_match(text)
}

impl<E: Engine> Segmenter<E> {
    pub fn new(asr: E, channel: u8) -> Self {
        Self::with_audio(asr, channel, false)
    }

    pub fn with_audio(asr: E, channel: u8, keep_audio: bool) -> Self {
        Segmenter {
            asr,
            channel,
            block: Vec::with_capacity(BLOCK_SAMPLES * 2),
            audio_ms: 0.0,
            text: String::new(),
            last_change_ms: 0.0,
            utterance_start_ms: -1.0,
            last_partial_ms: -PARTIAL_EVERY_MS,
            history: keep_audio.then(|| AudioHistory::new(HISTORY_MS * super::history::SAMPLE_RATE / 1000)),
            prev_end: 0,
            first_text: None,
            stats: Stats::default(),
        }
    }

    pub fn push(&mut self, pcm16: &[i16], out: &mut Vec<Event>) -> Result<(), String> {
        self.stats.chunks += 1;
        self.block.extend(pcm16.iter().map(|&s| s as f32 / 32768.0));
        if self.block.len() >= BLOCK_SAMPLES {
            self.flush_block(out)?;
        }
        Ok(())
    }

    fn flush_block(&mut self, out: &mut Vec<Event>) -> Result<(), String> {
        let joined = std::mem::take(&mut self.block);
        self.audio_ms += joined.len() as f64 / SAMPLE_RATE * 1000.0;
        if let Some(h) = self.history.as_mut() {
            h.push(&joined);
        }
        let rms = (joined.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>() / joined.len() as f64).sqrt();
        if rms < SILENCE_RMS {
            // Idle channel: no model call. A pending utterance still ends on time below; finalize flushes it.
            self.stats.skipped += 1;
        } else {
            self.asr.feed(&joined)?;
            self.stats.feeds += 1;
        }

        let text = self.asr.text()?;
        if text != self.text {
            if self.text.is_empty() && !text.is_empty() {
                self.utterance_start_ms = self.audio_ms;
                self.first_text = self.history.as_ref().map(|h| h.total);
            }
            self.text = text;
            self.last_change_ms = self.audio_ms;
            if !self.text.is_empty() && self.audio_ms - self.last_partial_ms >= PARTIAL_EVERY_MS {
                self.last_partial_ms = self.audio_ms;
                out.push(Event::Partial { channel: self.channel, text: self.text.clone() });
            }
        }
        if self.text.is_empty() {
            return Ok(());
        }
        let quiet_for = self.audio_ms - self.last_change_ms;
        if quiet_for >= END_SILENCE_MS || (sentence_done(&self.text) && quiet_for >= END_AFTER_SENTENCE_MS) {
            self.end_utterance(true, out)?;
        } else if self.audio_ms - self.utterance_start_ms >= MAX_UTTERANCE_MS {
            self.end_utterance(false, out)?;
        }
        Ok(())
    }

    pub fn end_utterance(&mut self, speech_final: bool, out: &mut Vec<Event>) -> Result<(), String> {
        if !self.block.is_empty() {
            let rest = std::mem::take(&mut self.block);
            if let Some(h) = self.history.as_mut() {
                h.push(&rest);
            }
            self.asr.feed(&rest)?;
        }
        let text = self.asr.finalize()?;
        self.asr.begin()?;
        self.text.clear();
        self.utterance_start_ms = -1.0;
        let mut audio = None;
        if let Some(h) = &self.history {
            let (start, end) = utterance_window(h.total, self.prev_end, self.first_text);
            if !text.is_empty() {
                audio = Some(h.slice16(start, end));
            }
            self.prev_end = end;
        }
        self.first_text = None;
        if !text.is_empty() {
            self.stats.utterances += 1;
            out.push(Event::Final { channel: self.channel, text, speech_final, audio });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake model that "hears" a scripted text growing word by word while audio is loud.
    struct Fake {
        words: Vec<&'static str>,
        heard: usize,
        feeds_per_word: usize,
        feeds: usize,
    }

    impl Engine for Fake {
        fn feed(&mut self, _pcm: &[f32]) -> Result<(), String> {
            self.feeds += 1;
            if self.feeds % self.feeds_per_word == 0 && self.heard < self.words.len() {
                self.heard += 1;
            }
            Ok(())
        }
        fn finalize(&mut self) -> Result<String, String> {
            let t = self.text()?;
            self.words.drain(..self.heard);
            self.heard = 0;
            Ok(t)
        }
        fn text(&mut self) -> Result<String, String> {
            Ok(self.words[..self.heard].join(" "))
        }
        fn begin(&mut self) -> Result<(), String> {
            Ok(())
        }
    }

    fn block(loud: bool) -> Vec<i16> {
        vec![if loud { 3000 } else { 0 }; BLOCK_SAMPLES]
    }

    #[test]
    fn a_finished_sentence_ends_after_700_ms_of_no_new_words() {
        let mut s = Segmenter::new(Fake { words: vec!["How", "are", "you?"], heard: 0, feeds_per_word: 1, feeds: 0 }, 1);
        let mut out = vec![];
        for _ in 0..3 {
            s.push(&block(true), &mut out).unwrap();
        }
        // 160 ms blocks of silence: the utterance ends once 700 ms passed without a change (5 blocks = 800 ms).
        for _ in 0..4 {
            s.push(&block(false), &mut out).unwrap();
        }
        assert!(!out.iter().any(|e| matches!(e, Event::Final { .. })), "ended too early: {out:?}");
        s.push(&block(false), &mut out).unwrap();
        assert_eq!(out.last(), Some(&Event::Final { channel: 1, text: "How are you?".into(), speech_final: true, audio: None }));
    }

    #[test]
    fn an_unfinished_sentence_waits_1_5_s() {
        let mut s = Segmenter::new(Fake { words: vec!["so", "how", "would"], heard: 0, feeds_per_word: 1, feeds: 0 }, 1);
        let mut out = vec![];
        for _ in 0..3 {
            s.push(&block(true), &mut out).unwrap();
        }
        for _ in 0..9 {
            s.push(&block(false), &mut out).unwrap(); // 1.44 s
        }
        assert!(!out.iter().any(|e| matches!(e, Event::Final { .. })));
        s.push(&block(false), &mut out).unwrap(); // 1.6 s
        assert!(matches!(out.last(), Some(Event::Final { text, .. }) if text == "so how would"));
    }

    #[test]
    fn digital_silence_is_not_fed_to_the_model() {
        let mut s = Segmenter::new(Fake { words: vec![], heard: 0, feeds_per_word: 1, feeds: 0 }, 0);
        let mut out = vec![];
        for _ in 0..5 {
            s.push(&block(false), &mut out).unwrap();
        }
        assert_eq!(s.stats.feeds, 0);
        assert_eq!(s.stats.skipped, 5);
        assert!(out.is_empty());
    }
}

#[cfg(test)]
mod audio_tests {
    use super::*;

    struct Echo(String);
    impl Engine for Echo {
        fn feed(&mut self, _pcm: &[f32]) -> Result<(), String> {
            self.0 = "Hello there.".into();
            Ok(())
        }
        fn finalize(&mut self) -> Result<String, String> {
            Ok(std::mem::take(&mut self.0))
        }
        fn text(&mut self) -> Result<String, String> {
            Ok(self.0.clone())
        }
        fn begin(&mut self) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn with_keep_audio_a_final_carries_its_utterance_audio() {
        let mut s = Segmenter::with_audio(Echo(String::new()), 1, true);
        let mut out = vec![];
        s.push(&vec![1000i16; BLOCK_SAMPLES], &mut out).unwrap();
        for _ in 0..5 {
            s.push(&vec![0i16; BLOCK_SAMPLES], &mut out).unwrap();
        }
        match out.last() {
            Some(Event::Final { audio: Some(a), text, .. }) => {
                assert_eq!(text, "Hello there.");
                assert_eq!(a.len(), 6 * BLOCK_SAMPLES, "from the start (within the 2 s pre-roll) to the end");
            }
            other => panic!("{other:?}"),
        }
    }
}

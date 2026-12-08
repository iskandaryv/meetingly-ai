//! Audio bookkeeping for the second pass (port of electron/services/asrAudio.ts): the speech worker keeps each
//! channel's recent audio so a finished utterance can be transcribed again by a more accurate model.

pub const SAMPLE_RATE: usize = 16_000;

/// The last `capacity` samples of one channel (float, mono, 16 kHz), with a running count of all samples seen.
pub struct AudioHistory {
    buf: Vec<f32>,
    /// Samples pushed so far; sample i (counted from the start) lives at i % capacity while still kept.
    pub total: usize,
}

impl AudioHistory {
    pub fn new(capacity: usize) -> AudioHistory {
        AudioHistory { buf: vec![0.0; capacity.max(1)], total: 0 }
    }

    fn capacity(&self) -> usize {
        self.buf.len()
    }

    pub fn push(&mut self, pcm: &[f32]) {
        let cap = self.capacity();
        let src = if pcm.len() > cap { &pcm[pcm.len() - cap..] } else { pcm };
        let at = (self.total + (pcm.len() - src.len())) % cap;
        let first = src.len().min(cap - at);
        self.buf[at..at + first].copy_from_slice(&src[..first]);
        if first < src.len() {
            self.buf[..src.len() - first].copy_from_slice(&src[first..]);
        }
        self.total += pcm.len();
    }

    /// Samples [start, end) as 16-bit PCM; the start moves up to the oldest sample still kept.
    pub fn slice16(&self, start: usize, end: usize) -> Vec<i16> {
        let cap = self.capacity();
        let from = start.max(self.total.saturating_sub(cap));
        let to = end.min(self.total);
        (from..to.max(from)).map(|i| (self.buf[i % cap] * 32767.0).round().clamp(-32768.0, 32767.0) as i16).collect()
    }
}

/// The samples of an utterance that just ended at `end`. The window opens 2 s before the first words appeared, but
/// never earlier than shortly (200 ms) before the previous utterance ended, and is at most 29.5 s long.
pub fn utterance_window(end: usize, prev_end: usize, first_text: Option<usize>) -> (usize, usize) {
    let ms = |n: usize| n * SAMPLE_RATE / 1000;
    let first = first_text.unwrap_or(prev_end) as i64;
    let mut start = (first - ms(2000) as i64).max(prev_end as i64 - ms(200) as i64).max(0);
    start = start.max(end as i64 - ms(29_500) as i64);
    ((start.max(0) as usize).min(end), end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_latest_samples_and_their_positions() {
        let mut h = AudioHistory::new(4);
        h.push(&[0.1, 0.2, 0.3]);
        h.push(&[0.4, 0.5]);
        assert_eq!(h.total, 5);
        assert_eq!(h.slice16(0, 5), vec![6553, 9830, 13107, 16384]); // sample 0 is gone
        h.push(&[0.0; 10]);
        assert_eq!(h.slice16(10, 15).len(), 4);
    }

    #[test]
    fn the_window_opens_before_the_first_words_but_not_into_the_previous_utterance() {
        let s = SAMPLE_RATE;
        assert_eq!(utterance_window(10 * s, 0, Some(5 * s)), (3 * s, 10 * s));
        assert_eq!(utterance_window(10 * s, 4 * s, Some(5 * s)), (4 * s - s / 5, 10 * s));
        assert_eq!(utterance_window(40 * s, 0, Some(0)), (40 * s - 29 * s - s / 2, 40 * s));
    }
}

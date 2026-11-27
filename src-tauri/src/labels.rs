//! Live "You" / "Others" labels.
//!
//! The recording has two sources: the microphone (you, plus the room) and the PC's own sound (the
//! far side of a Teams/Zoom call). For each ~100 ms chunk we note whether call audio was present.
//! A transcript line is "Others" when call audio was present for at least 30 % of its duration,
//! otherwise "You". No labels until 1 s of call audio has been heard, so in-room meetings (no call)
//! stay unlabelled and get "Speaker 1, 2…" from speaker identification afterwards.

use std::collections::VecDeque;

/// -45 dBFS as linear RMS: quieter than this counts as "no call audio".
const CALL_RMS: f32 = 0.0056;
const OTHERS_SHARE: f32 = 0.30;
const CALL_HEARD_MS: u64 = 1_000;
/// Keep enough history for the longest line (VAD max is ~15 s) plus slack.
const KEEP_MS: u64 = 60_000;

#[derive(Default)]
pub struct CallActivity {
    chunks: VecDeque<(u64, u64, bool)>, // (start ms, end ms, call audio present)
    call_heard_ms: u64,
}

impl CallActivity {
    pub fn record(&mut self, start_ms: u64, end_ms: u64, system_rms: f32) {
        let active = system_rms > CALL_RMS;
        if active {
            self.call_heard_ms += end_ms.saturating_sub(start_ms);
        }
        self.chunks.push_back((start_ms, end_ms, active));
        while self.chunks.front().is_some_and(|c| c.1 + KEEP_MS < end_ms) {
            self.chunks.pop_front();
        }
    }

    pub fn label(&self, start_ms: u64, end_ms: u64) -> Option<&'static str> {
        if self.call_heard_ms < CALL_HEARD_MS || end_ms <= start_ms {
            return None;
        }
        let (mut total, mut call) = (0u64, 0u64);
        for &(a, b, active) in &self.chunks {
            let overlap = b.min(end_ms).saturating_sub(a.max(start_ms));
            total += overlap;
            if active {
                call += overlap;
            }
        }
        if total == 0 {
            return None;
        }
        Some(if call as f32 >= OTHERS_SHARE * total as f32 { "Others" } else { "You" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(a: &mut CallActivity, from: u64, to: u64, rms: f32) {
        let mut t = from;
        while t < to {
            a.record(t, t + 100, rms);
            t += 100;
        }
    }

    #[test]
    fn no_labels_without_call_audio() {
        let mut a = CallActivity::default();
        feed(&mut a, 0, 10_000, 0.0);
        assert_eq!(a.label(1_000, 5_000), None);
    }

    #[test]
    fn others_when_call_audio_dominates_you_otherwise() {
        let mut a = CallActivity::default();
        feed(&mut a, 0, 4_000, 0.0); // you talk
        feed(&mut a, 4_000, 8_000, 0.05); // the call talks
        assert_eq!(a.label(0, 4_000), Some("You"));
        assert_eq!(a.label(4_000, 8_000), Some("Others"));
        // 25 % call audio → still you
        assert_eq!(a.label(1_000, 5_000), Some("You"));
        // 50 % → others
        assert_eq!(a.label(2_000, 6_000), Some("Others"));
    }

    #[test]
    fn old_history_is_dropped() {
        let mut a = CallActivity::default();
        feed(&mut a, 0, 200_000, 0.05);
        assert!(a.chunks.len() <= (KEEP_MS / 100 + 2) as usize);
    }
}

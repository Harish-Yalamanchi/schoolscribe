//! How long a summary will take, and whether it needs the larger context (more memory), worked out
//! before the model is loaded. Speeds are measured on each real summary run and saved by the app;
//! until then a cautious default for a laptop CPU at 4 threads is used.

use serde::{Deserialize, Serialize};

use crate::{CHUNK_TOKENS, FINAL_INPUT_TOKENS, NOTES_MAX_TOKENS, SINGLE_PASS_TOKENS, SMALL_CTX};

/// Measured on this computer (tokens per second), plus how many characters make a token.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Speed {
    pub read_tps: f64,
    pub write_tps: f64,
    pub chars_per_token: f64,
}

impl Default for Speed {
    /// Gemma 4 E2B on a school laptop CPU, 4 threads (measured 4 Dec 2026: ~52 read, ~11 write), rounded down.
    fn default() -> Self {
        Self { read_tps: 45.0, write_tps: 10.0, chars_per_token: 3.9 }
    }
}

impl Speed {
    /// Blends a new measurement into the saved one (recent runs count more), ignoring nonsense.
    pub fn blend(self, new: Speed) -> Speed {
        let mix = |old: f64, new: f64, lo: f64, hi: f64| {
            if new.is_finite() && (lo..=hi).contains(&new) { old * 0.4 + new * 0.6 } else { old }
        };
        Speed {
            read_tps: mix(self.read_tps, new.read_tps, 1.0, 5000.0),
            write_tps: mix(self.write_tps, new.write_tps, 0.2, 500.0),
            chars_per_token: mix(self.chars_per_token, new.chars_per_token, 1.5, 8.0),
        }
    }
}

/// Prompt text around the transcript (rules, template sections), in tokens, roughly.
const PROMPT_OVERHEAD: usize = 1000;
/// A typical length for finished minutes.
const TYPICAL_MINUTES: usize = 900;
/// Loading the model from disk.
const LOAD_SECS: f64 = 15.0;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub transcript_tokens: usize,
    /// The whole meeting is read in one pass (no chunk notes).
    pub single_pass: bool,
    /// Uses a context larger than the usual 8k: more memory.
    pub large_context: bool,
    pub seconds: u64,
}

/// `transcript_chars` / `notes_chars`: the text the model will read.
pub fn plan(transcript_chars: usize, notes_chars: usize, speed: Speed) -> Plan {
    let tokens = |chars: usize| (chars as f64 / speed.chars_per_token).ceil() as usize;
    let t = tokens(transcript_chars);
    let notes = tokens(notes_chars).min(crate::TEACHER_NOTES_MAX_TOKENS);
    let single_pass = t <= SINGLE_PASS_TOKENS && t + notes + PROMPT_OVERHEAD <= FINAL_INPUT_TOKENS;
    let (read, write, large_context) = if single_pass {
        let read = t + notes + PROMPT_OVERHEAD;
        (read, TYPICAL_MINUTES, read + crate::MAX_NEW_TOKENS > SMALL_CTX)
    } else {
        let chunks = t.div_ceil(CHUNK_TOKENS - 100).max(1);
        let chunk_notes = chunks * NOTES_MAX_TOKENS * 3 / 4;
        let read = t + chunks * 250 + chunk_notes + notes + PROMPT_OVERHEAD;
        let final_prompt = chunk_notes.min(FINAL_INPUT_TOKENS) + notes + PROMPT_OVERHEAD;
        (read, chunk_notes + TYPICAL_MINUTES, final_prompt + crate::MAX_NEW_TOKENS > SMALL_CTX)
    };
    let secs = LOAD_SECS + read as f64 / speed.read_tps + write as f64 / speed.write_tps;
    Plan { transcript_tokens: t, single_pass, large_context, seconds: secs.round() as u64 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_meetings_are_quick_one_pass_and_small() {
        let p = plan(8_000, 0, Speed::default()); // ~10 minutes of talk
        assert!(p.single_pass && !p.large_context);
        assert!(p.seconds < 4 * 60, "{p:?}");
    }

    #[test]
    fn hour_long_meetings_use_one_large_pass() {
        let p = plan(40_000, 0, Speed::default()); // ~10k tokens
        assert!(p.single_pass && p.large_context, "{p:?}");
        let longer = plan(55_000, 2_000, Speed::default());
        assert!(longer.seconds > p.seconds);
    }

    #[test]
    fn very_long_meetings_are_chunked_and_take_longer() {
        let p = plan(150_000, 0, Speed::default());
        assert!(!p.single_pass, "{p:?}");
        assert!(p.seconds > plan(40_000, 0, Speed::default()).seconds);
    }

    #[test]
    fn measured_speed_changes_the_estimate_and_bad_numbers_are_ignored() {
        let fast = Speed { read_tps: 200.0, write_tps: 30.0, chars_per_token: 4.0 };
        assert!(plan(40_000, 0, fast).seconds < plan(40_000, 0, Speed::default()).seconds);
        let s = Speed::default().blend(Speed { read_tps: f64::NAN, write_tps: 0.0, chars_per_token: 99.0 });
        assert_eq!(s, Speed::default());
        let b = Speed::default().blend(fast);
        assert!(b.read_tps > 40.0 && b.read_tps < 200.0);
    }
}

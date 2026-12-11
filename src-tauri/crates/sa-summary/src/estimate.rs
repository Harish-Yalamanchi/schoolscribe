//! How long a summary will take, worked out before the model is loaded. Speeds are measured on each real summary run and saved by the app;
//! until then a cautious default for a laptop CPU at 4 threads is used.

use serde::{Deserialize, Serialize};

use crate::sections::{brief, BLOCK_TOKENS, JOIN_READ, JOIN_WRITE, main_topics, questions_tokens, typical_new};

/// Measured on this computer (tokens per second), plus how many characters make a token.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Speed {
    pub read_tps: f64,
    pub write_tps: f64,
    pub chars_per_token: f64,
}

impl Default for Speed {
    /// Gemma 4 E4B on a school laptop CPU, 4 threads (measured 9 Dec 2026: ~24 read, ~5.7 write), rounded down.
    fn default() -> Self {
        Self { read_tps: 22.0, write_tps: 5.0, chars_per_token: 3.9 }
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

/// Loading the model from disk.
const LOAD_SECS: f64 = 15.0;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// How many parts the meeting is read in.
    pub parts: usize,
    pub seconds: u64,
}

/// `chars`: the text the model will read.
pub fn plan(chars: usize, speed: Speed) -> Plan {
    let t = (chars as f64 / speed.chars_per_token).ceil() as usize;
    if t <= brief::MAX_TOKENS {
        // Written in one go, then the jobs once more.
        let parts = t.div_ceil(brief::PART_TOKENS);
        let parts = if parts < 2 { 0 } else { parts };
        let read = t + 400 + parts * 30 + brief::PROMPT_TOKENS + 250;
        let write = parts * brief::NOTES_TYPICAL + brief::typical_new(t) + brief::ACTIONS_MAX_NEW / 2 + brief::DECISIONS_MAX_NEW / 3;
        let secs = LOAD_SECS + read as f64 / speed.read_tps + write as f64 / speed.write_tps;
        return Plan { parts: 1, seconds: secs.round() as u64 };
    }
    let parts = t.div_ceil(BLOCK_TOKENS).max(1);
    let join = usize::from(parts > 1);
    let topics = main_topics(t / parts, parts);
    let read = t + parts * questions_tokens(topics) + join * JOIN_READ;
    let write = parts * typical_new(topics) + join * JOIN_WRITE;
    let secs = LOAD_SECS + read as f64 / speed.read_tps + write as f64 / speed.write_tps;
    Plan { parts, seconds: secs.round() as u64 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_grows_with_the_meeting() {
        let short = plan(6_000, Speed::default());
        assert!(short.parts == 1 && short.seconds < 8 * 60, "{short:?}");
        let long = plan(51_000, Speed::default());
        assert_eq!(long.parts, 3);
        assert!((15 * 60..30 * 60).contains(&long.seconds), "{long:?}");
    }

    #[test]
    fn measured_speed_changes_the_estimate_and_bad_numbers_are_ignored() {
        let fast = Speed { read_tps: 200.0, write_tps: 30.0, chars_per_token: 4.0 };
        assert!(plan(40_000, fast).seconds < plan(40_000, Speed::default()).seconds);
        let s = Speed::default().blend(Speed { read_tps: f64::NAN, write_tps: 0.0, chars_per_token: 99.0 });
        assert_eq!(s, Speed::default());
        let b = Speed::default().blend(fast);
        assert!(b.read_tps > 40.0 && b.read_tps < 200.0);
    }
}

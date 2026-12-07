//! How long a summary will take, worked out before the model is loaded. Speeds are measured on each real summary run and saved by the app;
//! until then a cautious default for a laptop CPU at 4 threads is used.

use serde::{Deserialize, Serialize};

use crate::sections::{SECTION_OVERHEAD, SECTION_TOKENS, SECTION_TYPICAL_NEW};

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

/// Loading the model from disk.
const LOAD_SECS: f64 = 15.0;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// How many parts the meeting is read in.
    pub parts: usize,
    pub seconds: u64,
}

/// What a part of `tokens` usually takes to write: a short part has less to say.
pub(crate) fn typical_new(tokens: usize) -> usize {
    (tokens / 2).clamp(150, SECTION_TYPICAL_NEW)
}

/// `chars`: the text the model will read.
pub fn plan(chars: usize, speed: Speed) -> Plan {
    let t = (chars as f64 / speed.chars_per_token).ceil() as usize;
    let parts = t.div_ceil(SECTION_TOKENS).max(1);
    let read = t + parts * SECTION_OVERHEAD;
    let write = parts * typical_new(t / parts);
    let secs = LOAD_SECS + read as f64 / speed.read_tps + write as f64 / speed.write_tps;
    Plan { parts, seconds: secs.round() as u64 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_grows_with_the_meeting() {
        let short = plan(6_000, Speed::default());
        assert_eq!(short.parts, 1);
        assert!(short.seconds < 2 * 60 + 10, "{short:?}");
        // The 100-minute test meeting (~51,000 characters) took about 775 s.
        let long = plan(51_000, Speed::default());
        assert_eq!(long.parts, 8);
        assert!((650..850).contains(&long.seconds), "{long:?}");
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

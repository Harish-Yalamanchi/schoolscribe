//! Live "You" / "Others" labels.
//!
//! The microphone (you, plus the room) and the PC's own sound (the far side of a Teams/Zoom call)
//! are transcribed as two separate tracks, so people talking over each other are both kept.
//! Lines from the call track are "Others". Lines from the microphone are "You" once call audio has
//! been heard for 1 s in total; before that (and in in-room meetings, where there is no call) they
//! stay unlabelled and get "Speaker 1, 2…" from speaker identification afterwards.

use sa_stt::Track;

/// -45 dBFS as linear RMS: quieter than this counts as "no call audio".
pub const CALL_RMS: f32 = 0.0056;
const CALL_HEARD_MS: u64 = 1_000;

#[derive(Default)]
pub struct CallActivity {
    call_heard_ms: u64,
}

impl CallActivity {
    /// Notes one chunk of `ms` milliseconds whose call audio had loudness `system_rms`.
    pub fn record(&mut self, ms: u64, system_rms: f32) {
        if system_rms > CALL_RMS {
            self.call_heard_ms += ms;
        }
    }

    /// Has there been enough call audio to call this a call?
    pub fn heard(&self) -> bool {
        self.call_heard_ms >= CALL_HEARD_MS
    }

    pub fn label(&self, track: Track) -> Option<&'static str> {
        match track {
            Track::Call => Some("Others"),
            Track::Mic if self.heard() => Some("You"),
            Track::Mic => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(a: &mut CallActivity, ms: u64, rms: f32) {
        for _ in 0..ms / 100 {
            a.record(100, rms);
        }
    }

    #[test]
    fn no_labels_without_call_audio() {
        let mut a = CallActivity::default();
        feed(&mut a, 10_000, 0.0);
        assert_eq!(a.label(Track::Mic), None);
        // Quiet hiss on the call track isn't a call either.
        feed(&mut a, 10_000, 0.003);
        assert_eq!(a.label(Track::Mic), None);
    }

    #[test]
    fn mic_is_you_once_the_call_was_heard() {
        let mut a = CallActivity::default();
        feed(&mut a, 900, 0.05);
        assert_eq!(a.label(Track::Mic), None, "not yet 1 s of call audio");
        feed(&mut a, 100, 0.05);
        assert_eq!(a.label(Track::Mic), Some("You"));
        assert_eq!(a.label(Track::Call), Some("Others"));
        // Stays a call even when the call goes quiet.
        feed(&mut a, 60_000, 0.0);
        assert_eq!(a.label(Track::Mic), Some("You"));
    }
}

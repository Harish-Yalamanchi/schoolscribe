//! Speaker leak: without headphones, the microphone also picks up the call coming out of the
//! laptop speakers, so the same words would appear twice — once as "Others" (call track) and once
//! as "You" (mic track).
//!
//! Two checks, both needed before a "You" line is dropped:
//! 1. **Loudness pattern.** For every 10 ms we keep the loudness (dB) of the mic and of the call.
//!    A leaked line's mic loudness rises and falls with the call's over the same moment, a little
//!    later (sound travels from speaker to mic, plus buffering). We correlate the two patterns for
//!    delays of -100…+400 ms and take the best match. Your own voice, even while others talk, does
//!    not follow the call's pattern.
//! 2. **Words.** A suspected line is held until the call track has transcribed the same moment;
//!    it is dropped only if most of its words repeat what Others said just then, or — with no
//!    Others text to compare — when the loudness match is very strong.
//!
//! Short replies ("yes", "okay, thanks") are never dropped.

use std::collections::VecDeque;

use sa_stt::Segment;
use sa_stt::clean::norm_word;

const FRAME_SAMPLES: usize = 160; // 10 ms at 16 kHz
const FRAME_MS: u64 = 10;
const KEEP_FRAMES: usize = 6_000; // 60 s
const FLOOR_DB: f32 = -70.0;
/// Call quieter than this (dB) counts as silent.
const CALL_ACTIVE_DB: f32 = -45.0;
/// Delays tried, in frames (mic later than call is positive).
const MIN_LAG: i64 = -10;
const MAX_LAG: i64 = 40;
/// A line shorter than this (frames) can't be judged by its loudness pattern.
const MIN_FRAMES: usize = 30;

/// Loudness-pattern match at or above this → suspected leak (held until the words are checked).
pub const SUSPECT: f32 = 0.6;
/// With no Others text to compare, only a match this strong drops the line.
pub const STRONG: f32 = 0.9;
/// Share of the line's words found in what Others said around it.
pub const REPEATED_WORDS: f32 = 0.5;
/// Lines with this many words or fewer are always kept.
pub const SHORT_REPLY_WORDS: usize = 2;
/// Others lines within this many ms of the mic line count as "said just then".
const NEARBY_MS: u64 = 1_500;
/// A held line is decided at the latest this long after it ended (timeline ms).
const HOLD_MS: u64 = 4_000;

fn db(frame: &[f32]) -> f32 {
    if frame.is_empty() {
        return FLOOR_DB;
    }
    let ms = frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32;
    (10.0 * ms.max(1e-12).log10()).max(FLOOR_DB)
}

fn pearson(a: &[f32], b: &[f32]) -> Option<f32> {
    let n = a.len().min(b.len());
    if n < 2 {
        return None;
    }
    let (ma, mb) = (a[..n].iter().sum::<f32>() / n as f32, b[..n].iter().sum::<f32>() / n as f32);
    let (mut cov, mut va, mut vb) = (0.0f32, 0.0f32, 0.0f32);
    for i in 0..n {
        let (x, y) = (a[i] - ma, b[i] - mb);
        cov += x * y;
        va += x * x;
        vb += y * y;
    }
    // A flat pattern (silence, steady hum) says nothing.
    if va < 1.0 || vb < 1.0 {
        return None;
    }
    Some(cov / (va.sqrt() * vb.sqrt()))
}

/// 10 ms loudness of the mic and the call over the last minute, on the recording's timeline.
#[derive(Default)]
pub struct Envelope {
    mic: VecDeque<f32>,
    call: VecDeque<f32>,
    /// Frame number of `mic[0]` / `call[0]`.
    first: u64,
}

impl Envelope {
    /// Adds one chunk (mic and call are the same length, as in `AudioChunk`).
    pub fn push(&mut self, mic: &[f32], call: &[f32]) {
        for (i, m) in mic.chunks(FRAME_SAMPLES).enumerate() {
            self.mic.push_back(db(m));
            let c = call.get(i * FRAME_SAMPLES..((i + 1) * FRAME_SAMPLES).min(call.len())).unwrap_or(&[]);
            self.call.push_back(db(c));
        }
        self.trim();
    }

    /// Audio time skipped live (the transcriber fell behind): keep frame numbers in step.
    pub fn skip(&mut self, ms: u64) {
        for _ in 0..ms / FRAME_MS {
            self.mic.push_back(FLOOR_DB);
            self.call.push_back(FLOOR_DB);
        }
        self.trim();
    }

    fn trim(&mut self) {
        while self.mic.len() > KEEP_FRAMES {
            self.mic.pop_front();
            self.call.pop_front();
            self.first += 1;
        }
    }

    /// How closely the mic's loudness over [start_ms, end_ms) follows the call's (best delay),
    /// -1…1. None when it can't be judged: too short, outside the kept minute, or no call audio
    /// then (so it can't be leak).
    pub fn similarity(&self, start_ms: u64, end_ms: u64) -> Option<f32> {
        let (a, b) = (start_ms / FRAME_MS, end_ms / FRAME_MS);
        let end = self.first + self.mic.len() as u64;
        let (a, b) = (a.max(self.first), b.min(end));
        if b <= a || ((b - a) as usize) < MIN_FRAMES {
            return None;
        }
        let at = |v: &VecDeque<f32>, f: i64| -> Option<f32> {
            let i = f - self.first as i64;
            (i >= 0).then(|| v.get(i as usize).copied()).flatten()
        };
        let mic: Vec<f32> = (a..b).map(|f| at(&self.mic, f as i64).unwrap_or(FLOOR_DB)).collect();
        // Was the call audible during (or just before) this line?
        let window = (a as i64 - MAX_LAG)..(b as i64);
        let audible = window.clone().filter(|&f| at(&self.call, f).is_some_and(|d| d > CALL_ACTIVE_DB)).count();
        if (audible as f32) < 0.3 * (b - a) as f32 {
            return None;
        }
        let mut best: Option<f32> = None;
        for lag in MIN_LAG..=MAX_LAG {
            let call: Option<Vec<f32>> = (a..b).map(|f| at(&self.call, f as i64 - lag)).collect();
            if let Some(r) = call.and_then(|c| pearson(&mic, &c)) {
                best = Some(best.map_or(r, |x: f32| x.max(r)));
            }
        }
        best
    }
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(norm_word).filter(|w| !w.is_empty()).collect()
}

struct Held {
    seg: Segment,
    similarity: f32,
}

struct OthersLine {
    start_ms: u64,
    end_ms: u64,
    words: Vec<String>,
}

/// What became of a held line.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Keep(Segment),
    Dropped,
}

/// Holds suspected mic lines until they can be compared with what Others said.
#[derive(Default)]
pub struct LeakGuard {
    held: Vec<Held>,
    others: VecDeque<OthersLine>,
}

impl LeakGuard {
    /// A finished Others (call track) line.
    pub fn on_others(&mut self, seg: &Segment) {
        self.others.push_back(OthersLine { start_ms: seg.start_ms, end_ms: seg.end_ms, words: words(&seg.text) });
        while self.others.front().is_some_and(|o| o.end_ms + 60_000 < seg.end_ms) {
            self.others.pop_front();
        }
    }

    /// A finished mic line with its loudness-pattern match. Returns it straight back if it is
    /// clearly yours; otherwise holds it (see `release`).
    pub fn on_mic(&mut self, seg: Segment, similarity: Option<f32>) -> Option<Segment> {
        match similarity {
            Some(s) if s >= SUSPECT && words(&seg.text).len() > SHORT_REPLY_WORDS => {
                self.held.push(Held { seg, similarity: s });
                None
            }
            _ => Some(seg),
        }
    }

    /// Decides the held lines that can be decided at timeline position `now_ms` (all of them when
    /// `finishing`). Returns them in the order they were held.
    pub fn release(&mut self, now_ms: u64, finishing: bool) -> Vec<Outcome> {
        let mut out = Vec::new();
        let mut still = Vec::new();
        for h in std::mem::take(&mut self.held) {
            match self.judge(&h, now_ms, finishing) {
                Some(true) => out.push(Outcome::Dropped),
                Some(false) => out.push(Outcome::Keep(h.seg)),
                None => still.push(h),
            }
        }
        self.held = still;
        out
    }

    /// Some(true) = leak, Some(false) = keep, None = wait for the call track.
    fn judge(&self, h: &Held, now_ms: u64, finishing: bool) -> Option<bool> {
        let mine = words(&h.seg.text);
        let near: Vec<&OthersLine> = self
            .others
            .iter()
            .filter(|o| o.end_ms + NEARBY_MS >= h.seg.start_ms && o.start_ms <= h.seg.end_ms + NEARBY_MS)
            .collect();
        let theirs: std::collections::HashSet<&str> = near.iter().flat_map(|o| o.words.iter().map(String::as_str)).collect();
        let repeated = mine.iter().filter(|w| theirs.contains(w.as_str())).count() as f32 / mine.len().max(1) as f32;
        if repeated >= REPEATED_WORDS {
            return Some(true);
        }
        // The call track has finished the same moment (or we've waited long enough): decide.
        let covered = near.iter().any(|o| o.end_ms + 300 >= h.seg.end_ms);
        if covered || finishing || now_ms >= h.seg.end_ms + HOLD_MS {
            return Some(near.is_empty() && h.similarity >= STRONG);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_stt::Track;

    fn seg(track: Track, start_ms: u64, end_ms: u64, text: &str) -> Segment {
        Segment { start_ms, end_ms, text: text.into(), track, rms: 0.05 }
    }

    /// A syllable-like loudness pattern: `n` frames of 10 ms, deterministic.
    fn speechy(n: usize, seed: u32) -> Vec<f32> {
        let mut x = seed;
        let mut out = Vec::new();
        for i in 0..n {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let loud = if (x >> 16) % 3 == 0 { 0.002 } else { 0.05 + ((x >> 8) % 100) as f32 / 1000.0 };
            for j in 0..FRAME_SAMPLES {
                out.push(loud * if (i * FRAME_SAMPLES + j) % 2 == 0 { 1.0 } else { -1.0 });
            }
        }
        out
    }

    fn push_all(env: &mut Envelope, mic: &[f32], call: &[f32]) {
        for (m, c) in mic.chunks(1600).zip(call.chunks(1600)) {
            env.push(m, c);
        }
    }

    #[test]
    fn leaked_call_audio_matches_your_own_voice_does_not() {
        let call = speechy(500, 1);
        // Leak: the mic hears the call 120 ms later and quieter.
        let delay = 12 * FRAME_SAMPLES;
        let mut leak = vec![0.0; delay];
        leak.extend(call.iter().map(|s| s * 0.2));
        leak.truncate(call.len());
        let mut env = Envelope::default();
        push_all(&mut env, &leak, &call);
        let s = env.similarity(500, 4_500).unwrap();
        assert!(s >= STRONG, "leak should match strongly, got {s}");

        // You talking over the call: a different pattern.
        let you = speechy(500, 99);
        let mut env = Envelope::default();
        push_all(&mut env, &you, &call);
        let s = env.similarity(500, 4_500).unwrap();
        assert!(s < SUSPECT, "own voice should not match, got {s}");
    }

    #[test]
    fn no_call_audio_means_no_judgement() {
        let mut env = Envelope::default();
        let you = speechy(300, 5);
        push_all(&mut env, &you, &vec![0.0; you.len()]);
        assert_eq!(env.similarity(0, 3_000), None);
        // Too short to judge.
        assert_eq!(env.similarity(0, 200), None);
    }

    #[test]
    fn skip_keeps_frames_in_step() {
        let mut env = Envelope::default();
        env.push(&[0.1; 1600], &[0.1; 1600]);
        env.skip(500);
        assert_eq!(env.mic.len(), 10 + 50);
    }

    #[test]
    fn dropped_when_words_repeat_what_others_said() {
        let mut g = LeakGuard::default();
        let mic = seg(Track::Mic, 1_000, 4_000, "We should book the hall for Friday");
        assert!(g.on_mic(mic, Some(0.7)).is_none(), "held");
        assert!(g.release(4_100, false).is_empty(), "waits for the call track");
        g.on_others(&seg(Track::Call, 900, 4_100, "We should book the hall for Friday."));
        assert_eq!(g.release(4_200, false), vec![Outcome::Dropped]);
    }

    #[test]
    fn kept_when_words_differ_or_reply_is_short() {
        let mut g = LeakGuard::default();
        // Similar loudness but different words (you answered while they talked).
        let mic = seg(Track::Mic, 1_000, 4_000, "I can take the Year 7 group");
        assert!(g.on_mic(mic.clone(), Some(0.7)).is_none());
        g.on_others(&seg(Track::Call, 900, 4_100, "Who can run the excursion next term?"));
        assert_eq!(g.release(4_200, false), vec![Outcome::Keep(mic)]);
        // Short replies are never held or dropped, even when they repeat Others.
        let yes = seg(Track::Mic, 5_000, 5_400, "Yes.");
        assert!(g.on_mic(yes, Some(0.99)).is_some());
        // Clearly your own voice: kept straight away.
        assert!(g.on_mic(seg(Track::Mic, 6_000, 9_000, "Let me share my screen now"), Some(0.2)).is_some());
        assert!(g.on_mic(seg(Track::Mic, 6_000, 9_000, "Let me share my screen now"), None).is_some());
    }

    /// 16-bit PCM mono WAV → samples (test helper; no extra dependency).
    fn read_wav(path: &str) -> Vec<f32> {
        let b = std::fs::read(path).unwrap();
        let at = b.windows(4).position(|w| w == b"data").expect("data chunk") + 8;
        b[at..].chunks_exact(2).map(|p| i16::from_le_bytes([p[0], p[1]]) as f32 / 32768.0).collect()
    }

    /// Real speech through both tracks. Needs SA_MODELS_APPDATA, SA_CALL_WAV (the far side) and
    /// SA_YOU_WAV (another voice), both 16 kHz mono. The mic hears the call 150 ms late at a
    /// quarter of the level (laptop speakers, no headphones), then you speak with the call silent.
    #[test]
    #[ignore]
    fn integration_real_speech_leak() {
        let app = std::env::var("SA_MODELS_APPDATA").unwrap();
        let mut t = sa_stt::LiveTranscriber::new(&sa_stt::models::paths(std::path::Path::new(&app)).unwrap()).unwrap();
        let call_voice = read_wav(&std::env::var("SA_CALL_WAV").unwrap());
        let you = read_wav(&std::env::var("SA_YOU_WAV").unwrap());
        let gap = 16_000 * 2;
        let total = call_voice.len() + gap + you.len() + 16_000;
        let mut call = vec![0.0f32; total];
        call[..call_voice.len()].copy_from_slice(&call_voice);
        let delay = 16_000 * 15 / 100;
        let mut mic = vec![0.0f32; total];
        let mut noise = 1u32;
        for (i, m) in mic.iter_mut().enumerate() {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hiss = ((noise >> 9) as f32 / (1u32 << 23) as f32 - 0.5) * 0.002;
            let leak = if i >= delay { call[i - delay] * 0.25 } else { 0.0 };
            let own = i.checked_sub(call_voice.len() + gap).and_then(|j| you.get(j)).copied().unwrap_or(0.0);
            *m = leak + own + hiss;
        }
        let mut env = Envelope::default();
        let mut guard = LeakGuard::default();
        let mut activity = crate::labels::CallActivity::default();
        let (mut kept, mut dropped, mut others) = (Vec::new(), 0, Vec::new());
        let mut now = 0u64;
        let mut handle = |segs: Vec<Segment>, now: u64, finishing: bool, env: &Envelope, guard: &mut LeakGuard| {
            for s in segs.iter().filter(|s| s.track == Track::Call) {
                guard.on_others(s);
                others.push(s.text.clone());
            }
            for s in segs.into_iter().filter(|s| s.track == Track::Mic) {
                let sim = env.similarity(s.start_ms, s.end_ms);
                println!("mic line (similarity {sim:?}): {}", s.text);
                if let Some(k) = guard.on_mic(s, sim) {
                    kept.push(k.text);
                }
            }
            for o in guard.release(now, finishing) {
                match o {
                    Outcome::Keep(s) => kept.push(s.text),
                    Outcome::Dropped => dropped += 1,
                }
            }
        };
        for (m, c) in mic.chunks(1600).zip(call.chunks(1600)) {
            activity.record(100, (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt());
            env.push(m, c);
            now += 100;
            let mut segs = t.push_track(Track::Mic, m).unwrap();
            segs.extend(t.push_track(Track::Call, c).unwrap());
            handle(segs, now, false, &env, &mut guard);
        }
        handle(t.finish().unwrap(), now, true, &env, &mut guard);
        println!("Others: {others:#?}\nYou (kept): {kept:#?}\nleaked lines dropped: {dropped}");
        assert!(activity.heard());
        assert!(dropped >= 2, "the leaked call lines should be dropped");
        assert!(kept.iter().any(|k| k.to_lowercase().contains("bus group")), "your own line is kept");
    }

    #[test]
    fn without_others_text_only_a_strong_match_drops() {
        let mut g = LeakGuard::default();
        let weak = seg(Track::Mic, 1_000, 4_000, "the music in the background here");
        let strong = seg(Track::Mic, 1_000, 4_000, "and that is all for today folks");
        g.on_mic(weak.clone(), Some(0.7));
        g.on_mic(strong, Some(0.95));
        assert!(g.release(4_500, false).is_empty(), "still waiting");
        assert_eq!(g.release(8_000, false), vec![Outcome::Keep(weak), Outcome::Dropped]);
        // Stopping decides everything at once.
        g.on_mic(seg(Track::Mic, 9_000, 12_000, "one two three four"), Some(0.7));
        assert_eq!(g.release(12_000, true).len(), 1);
    }
}

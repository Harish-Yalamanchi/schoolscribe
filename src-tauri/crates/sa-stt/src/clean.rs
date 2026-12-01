//! Cleans recogniser output before anyone sees it.
//!
//! Speech models trained on subtitles sometimes write things nobody said: sound tags ("[Music]",
//! "(laughs)"), video boilerplate ("Thanks for watching", "Subtitles by …") and runaway repeats
//! ("no no no no no no"). Short polite lines ("Thank you.", "Bye.") are a classic hallucination on
//! near-silence, but people really say them, so those are dropped only when the audio was very quiet.

/// Segment loudness (linear RMS) under which a lone polite line is treated as made up (≈ -42 dBFS).
pub const QUIET_RMS: f32 = 0.008;

/// A phrase repeated this many times in a row (or more) is collapsed to one.
const RUNAWAY_REPEATS: usize = 4;
/// Longest phrase (in words) checked for runaway repetition.
const MAX_PHRASE_WORDS: usize = 4;

/// Words that mark a bracketed group as a sound tag rather than speech.
const SOUND_WORDS: &[&str] = &[
    "music", "applause", "laugh", "laughs", "laughing", "laughter", "chuckle", "chuckles", "cough", "coughs",
    "coughing", "sigh", "sighs", "inaudible", "unintelligible", "silence", "noise", "noises", "crosstalk",
    "background", "static", "beep", "beeping", "clapping", "cheering", "breathing", "sniffs", "throat", "blank",
    "audio", "sound", "sounds", "foreign", "speaking", "language", "indistinct", "mumbles", "mumbling",
];

/// Subtitle / video boilerplate. A sentence containing one of these is removed.
const BOILERPLATE: &[&str] = &[
    "thanks for watching",
    "thank you for watching",
    "thank you so much for watching",
    "thanks for listening",
    "thank you for listening",
    "please subscribe",
    "like and subscribe",
    "subscribe to my channel",
    "subscribe to the channel",
    "don't forget to subscribe",
    "see you in the next video",
    "see you next video",
    "subtitles by",
    "subtitled by",
    "captions by",
    "captioning by",
    "captioned by",
    "transcribed by",
    "transcription by",
    "translated by",
    "amara.org",
    "www.",
    ".com",
];

/// Lines people do say, but which are also made up on near-silence.
const POLITE_ONE_LINERS: &[&str] = &[
    "thank you", "thanks", "thank you very much", "thanks very much", "thank you so much", "bye", "bye bye",
    "goodbye", "you", "okay", "ok", "so", "yeah", "hmm", "um", "uh",
];

/// Lower-case letters/digits/apostrophes only, for comparisons.
pub fn norm_word(w: &str) -> String {
    w.chars()
        .filter(|c| c.is_alphanumeric() || *c == '\'')
        .flat_map(char::to_lowercase)
        .collect()
}

/// Cleans one segment. `rms` is the loudness of the segment's audio (None = unknown, e.g. text
/// from elsewhere: then polite one-liners are always kept). Returns None if nothing real is left.
pub fn clean_segment(text: &str, rms: Option<f32>) -> Option<String> {
    let t = strip_sound_tags(text);
    let t = strip_boilerplate(&t);
    let t = collapse_repeats(&t);
    let t = tidy(&t);
    if !t.chars().any(char::is_alphanumeric) {
        return None;
    }
    if rms.is_some_and(|r| r < QUIET_RMS) && is_polite_one_liner(&t) {
        return None;
    }
    Some(t)
}

fn is_polite_one_liner(t: &str) -> bool {
    let words: Vec<String> = t.split_whitespace().map(norm_word).filter(|w| !w.is_empty()).collect();
    let joined = words.join(" ");
    POLITE_ONE_LINERS.contains(&joined.as_str())
}

/// Removes "[...]" groups (always tags in recogniser output), "(...)" / "*...*" groups made of
/// sound words, and music symbols.
fn strip_sound_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let close = match c {
            '[' => Some(']'),
            '(' => Some(')'),
            '*' => Some('*'),
            _ => None,
        };
        if let Some(close) = close {
            if let Some(len) = chars[i + 1..].iter().position(|&x| x == close) {
                let inner: String = chars[i + 1..i + 1 + len].iter().collect();
                if c == '[' || is_sound_tag(&inner) {
                    i += len + 2;
                    out.push(' ');
                    continue;
                }
            }
        }
        if !matches!(c, '♪' | '♫' | '♬' | '♩') {
            out.push(c);
        }
        i += 1;
    }
    out
}

fn is_sound_tag(inner: &str) -> bool {
    let words: Vec<String> = inner.split_whitespace().map(norm_word).filter(|w| !w.is_empty()).collect();
    !words.is_empty() && words.len() <= 4 && words.iter().any(|w| SOUND_WORDS.contains(&w.as_str()))
}

/// Splits after . ! ? and drops sentences that contain boilerplate.
fn strip_boilerplate(text: &str) -> String {
    let mut kept = String::new();
    let mut sentence = String::new();
    let flush = |sentence: &mut String, kept: &mut String| {
        let lower = sentence.to_lowercase();
        if !BOILERPLATE.iter().any(|b| lower.contains(b)) {
            kept.push_str(sentence);
        }
        sentence.clear();
    };
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        sentence.push(c);
        // "www.example.com" must not split on its dots, so a sentence ends only before a space.
        if matches!(c, '.' | '!' | '?') && chars.peek().is_none_or(|n| n.is_whitespace()) {
            flush(&mut sentence, &mut kept);
        }
    }
    flush(&mut sentence, &mut kept);
    kept
}

/// "no no no no no" → "no"; "I think I think I think I think" → "I think". Shorter runs stay
/// ("no, no, no" is real speech).
fn collapse_repeats(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let keys: Vec<String> = words.iter().map(|w| norm_word(w)).collect();
    let mut out: Vec<&str> = Vec::with_capacity(words.len());
    let mut i = 0;
    'outer: while i < words.len() {
        for n in 1..=MAX_PHRASE_WORDS {
            if i + n * RUNAWAY_REPEATS > words.len() || keys[i..i + n].iter().any(String::is_empty) {
                continue;
            }
            let mut reps = 1;
            while i + (reps + 1) * n <= words.len() && keys[i + reps * n..i + (reps + 1) * n] == keys[i..i + n] {
                reps += 1;
            }
            if reps >= RUNAWAY_REPEATS {
                // Keep one copy, with the punctuation of the last repeat (usually the sentence end).
                out.extend_from_slice(&words[i..i + n - 1]);
                out.push(words[i + reps * n - 1]);
                i += reps * n;
                continue 'outer;
            }
        }
        out.push(words[i]);
        i += 1;
    }
    out.join(" ")
}

/// Collapses spaces, removes spaces before punctuation and stray leading punctuation.
fn tidy(text: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::with_capacity(joined.len());
    for c in joined.chars() {
        if matches!(c, '.' | ',' | '!' | '?' | ';' | ':') && out.ends_with(' ') {
            out.pop();
        }
        out.push(c);
    }
    out.trim_start_matches(|c: char| matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | '-') || c.is_whitespace())
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOUD: Option<f32> = Some(0.1);
    const QUIET: Option<f32> = Some(0.002);

    #[test]
    fn removes_sound_tags() {
        assert_eq!(clean_segment("[Music]", LOUD), None);
        assert_eq!(clean_segment("(laughs) That's right.", LOUD).as_deref(), Some("That's right."));
        assert_eq!(clean_segment("So [inaudible] the budget.", LOUD).as_deref(), Some("So the budget."));
        assert_eq!(clean_segment("♪ ♪", LOUD), None);
        assert_eq!(clean_segment("*coughs* Sorry.", LOUD).as_deref(), Some("Sorry."));
        // Real words in brackets stay.
        assert_eq!(
            clean_segment("The excursion (the one in March) is booked.", LOUD).as_deref(),
            Some("The excursion (the one in March) is booked.")
        );
    }

    #[test]
    fn removes_subtitle_boilerplate() {
        assert_eq!(clean_segment("Thanks for watching!", LOUD), None);
        assert_eq!(clean_segment("Subtitles by the Amara.org community", LOUD), None);
        assert_eq!(
            clean_segment("We'll meet on Friday. Thank you for watching.", LOUD).as_deref(),
            Some("We'll meet on Friday.")
        );
        assert_eq!(clean_segment("Please subscribe to my channel.", LOUD), None);
    }

    #[test]
    fn collapses_runaway_repetition() {
        assert_eq!(clean_segment("no no no no no", LOUD).as_deref(), Some("no"));
        assert_eq!(clean_segment("No, no, no, no, no, no.", LOUD).as_deref(), Some("no."));
        assert_eq!(clean_segment("I think I think I think I think we should.", LOUD).as_deref(), Some("I think we should."));
        // Real, shorter repeats stay.
        assert_eq!(clean_segment("No, no, no, that's fine.", LOUD).as_deref(), Some("No, no, no, that's fine."));
        assert_eq!(clean_segment("very very good", LOUD).as_deref(), Some("very very good"));
    }

    #[test]
    fn polite_one_liners_dropped_only_when_quiet() {
        assert_eq!(clean_segment("Thank you.", QUIET), None);
        assert_eq!(clean_segment("Bye.", QUIET), None);
        assert_eq!(clean_segment("Thank you.", LOUD).as_deref(), Some("Thank you."));
        assert_eq!(clean_segment("Bye.", LOUD).as_deref(), Some("Bye."));
        // Unknown loudness: keep.
        assert_eq!(clean_segment("Thank you.", None).as_deref(), Some("Thank you."));
        // A quiet but real sentence is kept.
        assert_eq!(clean_segment("Thank you, Sarah, for the report.", QUIET).as_deref(), Some("Thank you, Sarah, for the report."));
        assert_eq!(clean_segment("Yes.", QUIET).as_deref(), Some("Yes."));
    }

    #[test]
    fn ordinary_text_is_unchanged() {
        let s = "Let's move the parent-teacher night to Thursday the 14th, okay?";
        assert_eq!(clean_segment(s, LOUD).as_deref(), Some(s));
        assert_eq!(clean_segment("  spaced   out  text . ", LOUD).as_deref(), Some("spaced out text."));
    }
}

//! Tidies a transcript before the summary model reads it (the saved transcript is never changed).
//!
//! Small models do better with less noise: lines that are only backchannel ("Yeah.", "Mm.",
//! "Uh-huh.", "Thank you.") are left out, timestamps are dropped, and one speaker's consecutive lines
//! are joined into a single turn. That typically removes a quarter to a third of the tokens.
//! Long dead stretches (a minute or more where every line is one to three words) are dropped too;
//! a short line on its own ("Agreed.", "Yes, do it.") is always kept.

/// One saved transcript line.
pub struct Line<'a> {
    /// When the line starts (None when unknown: then no dead stretch is dropped around it).
    pub start_ms: Option<u64>,
    pub speaker: Option<&'a str>,
    pub text: &'a str,
}

/// A run of consecutive short lines spanning at least this long is dead air for the model.
pub const DEAD_STRETCH_MS: u64 = 60_000;
/// …and it must have at least this many lines, so an isolated short line is never dropped.
const DEAD_STRETCH_MIN_LINES: usize = 3;

fn is_short(text: &str) -> bool {
    (1..=3).contains(&words(text).count())
}

/// Which lines to keep: false for lines inside a dead stretch (consecutive 1–3-word lines whose
/// start times span at least `DEAD_STRETCH_MS`).
pub fn keep_mask(lines: &[Line]) -> Vec<bool> {
    let mut keep = vec![true; lines.len()];
    let mut i = 0;
    while i < lines.len() {
        if !is_short(lines[i].text) || lines[i].start_ms.is_none() {
            i += 1;
            continue;
        }
        let mut j = i;
        while j + 1 < lines.len() && is_short(lines[j + 1].text) && lines[j + 1].start_ms.is_some() {
            j += 1;
        }
        let span = lines[j].start_ms.unwrap_or(0).saturating_sub(lines[i].start_ms.unwrap_or(0));
        if j + 1 - i >= DEAD_STRETCH_MIN_LINES && span >= DEAD_STRETCH_MS {
            keep[i..=j].iter_mut().for_each(|k| *k = false);
        }
        i = j + 1;
    }
    keep
}

/// Words that carry no content on their own. "Yes", "no", "agreed" and "sure" are *not* here:
/// they can be the answer to a decision.
const FILLER: &[&str] = &[
    "yeah", "yep", "yup", "mm", "mmm", "mhm", "mm-hmm", "mmhmm", "uh-huh", "uh", "um", "umm", "er", "erm", "ah",
    "oh", "hmm", "okay", "ok", "right", "cool", "alright", "thanks", "thank", "you", "so", "well", "great",
];

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '-').to_lowercase())
        .filter(|w| !w.is_empty())
}

/// True when every word of the line is filler ("Yeah.", "Okay, thank you.", "Mm-hmm.").
pub fn is_filler(text: &str) -> bool {
    let mut any = false;
    for w in words(text) {
        any = true;
        if !FILLER.contains(&w.as_str()) {
            return false;
        }
    }
    // "Thank you" alone is filler, but a lone "you" as a whole line is too.
    any
}

/// The transcript as the model should read it: "Speaker: text" turns, fillers and dead stretches
/// dropped, no times.
pub fn transcript_for_model(lines: &[Line]) -> String {
    let mut out = String::new();
    let mut current: Option<Option<&str>> = None;
    let keep = keep_mask(lines);
    for (line, _) in lines.iter().zip(keep).filter(|(_, k)| *k) {
        let text = line.text.trim();
        if text.is_empty() || is_filler(text) {
            continue;
        }
        if current == Some(line.speaker) {
            out.push(' ');
        } else {
            if current.is_some() {
                out.push('\n');
            }
            if let Some(s) = line.speaker {
                out.push_str(s);
                out.push_str(": ");
            }
            current = Some(line.speaker);
        }
        out.push_str(text);
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l<'a>(speaker: Option<&'a str>, text: &'a str) -> Line<'a> {
        Line { start_ms: None, speaker, text }
    }

    fn t<'a>(secs: u64, text: &'a str) -> Line<'a> {
        Line { start_ms: Some(secs * 1000), speaker: Some("Others"), text }
    }

    #[test]
    fn dead_stretches_go_but_isolated_short_lines_stay() {
        let lines = [
            t(0, "Let's look at the excursion budget now."),
            t(5, "Agreed."), // isolated short line: kept
            t(8, "The bus costs four hundred dollars."),
            t(20, "Okay."),
            t(40, "Hello?"),
            t(55, "Can you hear?"),
            t(75, "Yes."),
            t(85, "Sorry, go on."), // run of 5 short lines over 65 s: dropped
            t(90, "Right, reports are due on the 28th."),
            t(95, "Yes, do it."),
            t(100, "Good."), // short run over 5 s: kept
            t(110, "Next item is the carnival."),
        ];
        let keep = keep_mask(&lines);
        let kept: Vec<&str> = lines.iter().zip(&keep).filter(|(_, k)| **k).map(|(l, _)| l.text).collect();
        assert_eq!(
            kept,
            [
                "Let's look at the excursion budget now.",
                "Agreed.",
                "The bus costs four hundred dollars.",
                "Right, reports are due on the 28th.",
                "Yes, do it.",
                "Good.",
                "Next item is the carnival."
            ]
        );
        // A short line on its own is never dropped, however long the gap around it.
        let lone = [t(0, "Long sentence about the plan here."), t(200, "Agreed."), t(400, "Another long sentence here today.")];
        assert!(keep_mask(&lone).iter().all(|k| *k));
        // Without times nothing is dropped.
        let untimed: Vec<Line> = (0..10).map(|_| l(Some("You"), "Yes.")).collect();
        assert!(keep_mask(&untimed).iter().all(|k| *k));
        // And the model text leaves the dead stretch out.
        let text = transcript_for_model(&lines);
        assert!(!text.contains("Can you hear?") && text.contains("Agreed.") && text.contains("Yes, do it."));
    }

    #[test]
    fn fillers_are_recognised_but_answers_are_kept() {
        for f in ["Yeah.", "Mm.", "Uh-huh.", "Mm-hmm.", "Thank you.", "Okay, thank you.", "Yep", "Right, right."] {
            assert!(is_filler(f), "{f}");
        }
        for keep in ["Yes.", "No.", "Agreed.", "Sure, I can do that.", "Thank you, Millie, for the report.", "Okay, Friday then."] {
            assert!(!is_filler(keep), "{keep}");
        }
    }

    #[test]
    fn turns_are_merged_and_fillers_dropped() {
        let lines = [
            l(Some("You"), "Okay, let's start."),
            l(Some("Others"), "Yeah."),
            l(Some("You"), "First, the excursion."),
            l(Some("You"), "It's on Friday."),
            l(Some("Speaker 2"), "Mm."),
            l(Some("Speaker 2"), "I can drive."),
            l(None, "Unlabelled line."),
        ];
        assert_eq!(
            transcript_for_model(&lines),
            "You: Okay, let's start. First, the excursion. It's on Friday.\nSpeaker 2: I can drive.\nUnlabelled line.\n"
        );
        assert_eq!(transcript_for_model(&[l(Some("You"), "Thanks.")]), "");
    }
}

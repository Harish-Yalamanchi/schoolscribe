//! Tidies a transcript before the summary model reads it (the saved transcript is never changed).
//!
//! Small models do better with less noise: lines that are only backchannel ("Yeah.", "Mm.",
//! "Uh-huh.", "Thank you.") are left out, timestamps are dropped, and one speaker's consecutive lines
//! are joined into a single turn. That typically removes a quarter to a third of the tokens.

/// One saved transcript line.
pub struct Line<'a> {
    pub speaker: Option<&'a str>,
    pub text: &'a str,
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

/// The transcript as the model should read it: "Speaker: text" turns, fillers dropped, no times.
pub fn transcript_for_model(lines: &[Line]) -> String {
    let mut out = String::new();
    let mut current: Option<Option<&str>> = None;
    for line in lines {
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
        Line { speaker, text }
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

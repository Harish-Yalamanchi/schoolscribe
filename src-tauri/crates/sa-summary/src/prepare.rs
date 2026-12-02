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
    turns(lines, |s| s.map(|s| format!("{s}: ")).unwrap_or_default())
}

/// The same for LFM2-Transcript, which was trained on "**Speaker**: text" lines. Unlabelled lines
/// (in-room meetings before speakers are identified) become "**Speaker**".
pub fn transcript_for_transcript_model(lines: &[Line]) -> String {
    turns(lines, |s| format!("**{}**: ", s.unwrap_or("Speaker")))
}

/// Distinct speakers in order of first appearance ("You, Others, Speaker 2").
pub fn participants(lines: &[Line]) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for l in lines {
        if let Some(s) = l.speaker {
            if !seen.contains(&s) {
                seen.push(s);
            }
        }
    }
    if seen.is_empty() { "Not recorded".to_string() } else { seen.join(", ") }
}

/// Common French words that are rare in English. LFM2-Transcript is English-only, so a meeting where
/// these make up a good share of the words goes to Gemma instead.
const FRENCH: &[&str] = &[
    "le", "la", "les", "des", "est", "et", "je", "nous", "vous", "pour", "que", "qui", "pas", "une", "dans",
    "avec", "sur", "c'est", "il", "elle", "ils", "mais", "ou", "donc", "alors", "très", "bien", "aussi",
    "du", "au", "aux", "ce", "cette", "sont", "être", "avoir", "fait", "plus", "on", "ça", "oui", "non",
    "merci", "bonjour", "élèves", "classe", "parce",
];

/// True when the text looks like French (a meeting held in French, not an English meeting about French).
pub fn looks_french(text: &str) -> bool {
    let (mut total, mut french) = (0usize, 0usize);
    for w in text.split(|c: char| !(c.is_alphabetic() || c == '\'' || c == '’')) {
        if w.is_empty() {
            continue;
        }
        total += 1;
        if FRENCH.contains(&w.to_lowercase().replace('’', "'").as_str()) {
            french += 1;
        }
    }
    total >= 30 && french * 100 >= total * 15
}

fn turns(lines: &[Line], label: impl Fn(Option<&str>) -> String) -> String {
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
            out.push_str(&label(line.speaker));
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
        assert_eq!(
            transcript_for_transcript_model(&lines),
            "**You**: Okay, let's start. First, the excursion. It's on Friday.
**Speaker 2**: I can drive.
**Speaker**: Unlabelled line.
"
        );
        assert_eq!(participants(&lines), "You, Others, Speaker 2");
    }

    #[test]
    fn french_meetings_are_recognised() {
        let fr = "Bonjour à tous. Alors, pour la sortie de vendredi, les élèves de la classe de sixième partent à neuf heures. Est-ce que vous avez les autorisations des parents ? Oui, je les ai presque toutes, il en manque deux. Très bien, merci. Ensuite, c'est le bulletin : il faut finir les commentaires avant le vingt-huit.";
        assert!(looks_french(fr));
        let en = "Okay, first item is the French enrichment program for next term. We run it on Wednesday afternoons for the Year 6 students who are ready for the DELF. Vincent can take the first group from week two, and we need a CRT to cover his class. Merci, as they say. Next, the athletics carnival on the 21st.";
        assert!(!looks_french(en));
        assert!(!looks_french("Oui."), "too short to judge");
    }
}

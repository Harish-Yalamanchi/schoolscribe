//! Minutes written from facts.
//!
//! 1. The model reads the meeting in short parts and picks out at most `FACTS_PER_PART` facts from
//!    each: decisions, actions, dates, changes, concerns and questions.
//! 2. Code checks each fact against that part of the transcript. Something is listed under Decisions
//!    or Action items only if people's own words nearby sound like one; otherwise it is an ordinary
//!    point. Numbers, days and names that part never mentions are marked "please check".
//! 3. The model is asked which words in the facts look misheard; those are marked "please check" too.
//! 4. The model groups the ordinary points by topic, joins duplicates and cites the facts behind each
//!    bullet. Code compares each bullet with its facts: one that changes a number, a day, a name or a
//!    "not" is replaced by the facts themselves, and facts the model left out are added back.
//!
//! Decisions and actions never go through step 4, so grouping can't change them. A changed meaning can
//! still get through step 1, which is why the app says the minutes are a draft.

use std::collections::HashSet;
use std::ops::Range;

use crate::prepare::{self, Line};
use crate::templates::Template;

pub const DECISIONS_HEADING: &str = "Decisions (please confirm)";
pub const ACTIONS_HEADING: &str = "Action items (please confirm)";
pub const NOTES_HEADING: &str = "From your notes";
/// Exact quotes, in minutes written by 0.8.0.
const OLD_TASKS_HEADING: &str = "Possible tasks and decisions (please confirm)";
const OTHER_TOPIC: &str = "Other points";

/// Asked for in each part. Parts are short, because this many from a long part skips real content.
const FACTS_PER_PART: usize = 5;
/// Kept per part even if the model writes more than it was asked for.
const MAX_FACTS_PER_PART: usize = 8;
/// Parts grow with the meeting (about `USUAL_PARTS` of them) between these sizes, in tokens.
const PART_MIN: usize = 200;
const PART_MAX: usize = 700;
const USUAL_PARTS: usize = 6;
/// Lines repeated at the start of the next part, so a topic isn't cut in half.
const OVERLAP: usize = 3;
pub const PART_MAX_NEW: usize = 450;
/// What one part usually takes to write, and the prompt around it (for the estimate and the bar).
pub const PART_TYPICAL_NEW: usize = 170;
pub const PART_OVERHEAD: usize = 480;
/// Facts grouped at a time; more than this and the model starts to skip some.
const GROUP_MAX: usize = 60;
pub const GROUP_OVERHEAD: usize = 230;
/// One fact in the grouping step, read or written.
pub const FACT_TOKENS: usize = 30;
const BULLETS_PER_TOPIC: usize = 3;
/// Facts asked about at a time when looking for misheard words.
const MISHEARD_BATCH: usize = 12;
pub const MISHEARD_MAX_NEW: usize = 60;
/// A longer transcript line (an imported file can be one paragraph) is split on sentences.
const MAX_LINE_WORDS: usize = 120;

/// How long each part of a meeting of `total` tokens should be.
pub fn part_tokens(total: usize) -> usize {
    (total / USUAL_PARTS).clamp(PART_MIN, PART_MAX)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub start_ms: Option<u64>,
    pub speaker: Option<String>,
    pub text: String,
}

/// The lines the model reads: fillers and dead stretches dropped, over-long lines split.
pub fn source_lines(lines: &[Line]) -> Vec<Source> {
    let keep = prepare::keep_mask(lines);
    let mut out = Vec::new();
    for (l, _) in lines.iter().zip(keep).filter(|(_, k)| *k) {
        let text = l.text.trim();
        if text.is_empty() || prepare::is_filler(text) {
            continue;
        }
        for piece in split_long(text) {
            out.push(Source { start_ms: l.start_ms, speaker: l.speaker.map(str::to_string), text: piece });
        }
    }
    out
}

/// The teacher's notes as lines, for a meeting that has notes but no transcript.
pub fn note_lines(notes: &str) -> Vec<Source> {
    tidy_notes(notes)
        .into_iter()
        .flat_map(|l| split_long(&l))
        .map(|text| Source { start_ms: None, speaker: None, text })
        .collect()
}

fn split_long(text: &str) -> Vec<String> {
    if text.split_whitespace().count() <= MAX_LINE_WORDS {
        return vec![text.to_string()];
    }
    let (mut out, mut cur) = (Vec::new(), Vec::new());
    for w in text.split_whitespace() {
        cur.push(w);
        if (cur.len() >= MAX_LINE_WORDS / 3 && w.ends_with(['.', '?', '!'])) || cur.len() >= MAX_LINE_WORDS {
            out.push(cur.join(" "));
            cur.clear();
        }
    }
    if !cur.is_empty() {
        out.push(cur.join(" "));
    }
    out
}

/// Lines as the model reads them: a speaker label only where the speaker changes.
pub fn text_of(lines: &[Source]) -> String {
    let mut out = String::new();
    let mut last: Option<&str> = None;
    for l in lines {
        if let Some(s) = l.speaker.as_deref().filter(|s| last != Some(*s)) {
            out.push_str(s);
            out.push_str(": ");
        }
        last = l.speaker.as_deref();
        out.push_str(&l.text);
        out.push('\n');
    }
    out
}

/// Even parts of about `max_tokens` at most, so a long meeting doesn't end with a tiny one.
pub fn split(lines: &[Source], max_tokens: usize, count: &dyn Fn(&str) -> usize) -> Vec<Range<usize>> {
    let sizes: Vec<usize> = lines.iter().map(|l| count(&l.text) + 1).collect();
    let total: usize = sizes.iter().sum();
    if total == 0 {
        return Vec::new();
    }
    let target = total.div_ceil(total.div_ceil(max_tokens.max(1)));
    let (mut out, mut start, mut used) = (Vec::new(), 0, 0);
    for (i, n) in sizes.iter().enumerate() {
        used += n;
        if used >= target && i + 1 < sizes.len() {
            out.push(start..i + 1);
            start = i + 1;
            used = 0;
        }
    }
    out.push(start..sizes.len());
    out.into_iter().map(|r: Range<usize>| r.start.saturating_sub(OVERLAP)..r.end).collect()
}

/// `notes_only`: the text is the teacher's notes, not a transcript.
pub fn prompt(text: &str, template: &Template, notes_only: bool) -> String {
    let what = if notes_only {
        "Below are notes a teacher typed during a meeting."
    } else {
        "Below is part of a meeting, written down by speech recognition, so some words are wrong."
    };
    let focus = if template.focus.is_empty() { String::new() } else { format!(" {}", template.focus) };
    let (extra, names) = if template.about_student {
        ("PROGRESS = how the student is going, and supports in place", "Use the student's name as it is written.")
    } else {
        ("RESULT = a result someone reported, with its numbers", "Never write the name of a student. Write \"a student\" for one child and \"students\" for more.")
    };
    format!(
        "{what} Pick out the facts that belong in the minutes.{focus}\n\n\
Kinds of facts:\n\
DECISION = something the group settled\n\
ACTION = a job someone said they will do, or was asked to do\n\
DATE = a day, date, time or deadline\n\
CHANGE = something that is new or different from before\n\
CONCERN = a problem or worry\n\
QUESTION = something still not answered\n\
{extra}\n\n\
Write the {FACTS_PER_PART} most important facts at most, one per line, like this:\n\
KIND | topic in two or three words | one full sentence that makes sense on its own, with the days, numbers and reasons that were said\n\n\
Rules:\n\
- Put everything said about the same thing in one line. Never join two different things.\n\
- Use only what was said. An idea that was only suggested is not a DECISION: say it was suggested. If an idea was turned down, say so.\n\
- Write about people from the outside: never I, we, you or my. Write \"Someone will …\" when the transcript doesn't say who.\n\
- Name a person only if the transcript says the name. Never guess who was speaking.\n\
- Some words were heard wrong. When a word or name makes no sense, copy it exactly and write (please check) after it, like this: the Blue Vent (please check) app. Never guess what it means.\n\
- {names}\n\
- Only school business. Skip greetings, jokes and small talk, and anything personal about staff: their health, family, plans or other jobs.\n\n\
Transcript:\n---\n{}\n---\n\n\
Now write the facts: school business only, {}and (please check) after any word that makes no sense.",
        text.trim_end(),
        // A small model follows what it read last.
        if template.about_student { "" } else { "no student names, " }
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Decision,
    Action,
    Point,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    pub kind: Kind,
    pub topic: String,
    pub text: String,
}

const KINDS: &[(&str, Kind)] = &[
    ("DECISION", Kind::Decision),
    ("ACTION", Kind::Action),
    ("DATE", Kind::Point),
    ("CHANGE", Kind::Point),
    ("CONCERN", Kind::Point),
    ("QUESTION", Kind::Point),
    ("PROGRESS", Kind::Point),
    ("RESULT", Kind::Point),
    ("KIND", Kind::Point), // our placeholder, copied
];

fn strip_prefix_ci<'a>(s: &'a str, p: &str) -> Option<&'a str> {
    s.get(..p.len()).filter(|h| h.eq_ignore_ascii_case(p)).map(|_| &s[p.len()..])
}

fn strip_marker(line: &str) -> &str {
    let l = line.trim();
    if let Some(r) = ["- ", "* ", "• "].iter().find_map(|m| l.strip_prefix(m)) {
        return r.trim();
    }
    match l.split_once(". ") {
        Some((n, r)) if !n.is_empty() && n.len() < 3 && n.chars().all(|c| c.is_ascii_digit()) => r.trim(),
        _ => l,
    }
}

/// Starts with a capital and ends like a sentence.
fn tidy_sentence(text: &str) -> String {
    let t = text.replace("**", "").split_whitespace().collect::<Vec<_>>().join(" ");
    let mut c = t.chars();
    let mut out = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    if !out.is_empty() && !out.ends_with(['.', '!', '?', ')', '…']) {
        out.push('.');
    }
    out
}

/// "The results were discussed." says nothing.
fn says_nothing(text: &str) -> bool {
    let w = words(text);
    w.len() < 3 || (w.len() < 14 && w.last().is_some_and(|l| l == "discussed" || l == "mentioned") && number_values(text).is_empty())
}

/// Reads the facts of one part. `cut`: the model ran out of room, so an unfinished last line is dropped.
pub fn parse(raw: &str, cut: bool) -> Vec<Fact> {
    let mut lines: Vec<&str> = raw.lines().map(strip_marker).filter(|l| !l.is_empty()).collect();
    if cut && lines.last().is_some_and(|l| !l.ends_with(['.', '!', '?', ')'])) {
        lines.pop();
    }
    let (mut out, mut loose) = (Vec::new(), Vec::new());
    for l in lines {
        let clean = l.replace("**", "");
        let clean = clean.trim_matches(|c: char| c == '|' || c.is_whitespace());
        let kind = KINDS.iter().find_map(|(name, k)| {
            let rest = strip_prefix_ci(clean, name)?.trim_start();
            rest.strip_prefix(['|', ':']).map(|r| (*k, r.trim()))
        });
        let kind = kind.or_else(|| {
            let (k, rest) = clean.split_once('|')?;
            let k = k.trim();
            (!k.is_empty() && k.chars().all(|c| c.is_ascii_uppercase())).then(|| (Kind::Point, rest.trim()))
        });
        match kind {
            Some((kind, rest)) => {
                let (topic, text) = rest.split_once('|').unwrap_or(("", rest));
                let text = tidy_sentence(&text.replace('|', " "));
                if !says_nothing(&text) {
                    out.push(Fact { kind, topic: topic.trim().to_string(), text });
                }
            }
            None if !clean.ends_with(':') && !clean.starts_with(['#', '-']) && clean.split_whitespace().count() >= 5 => {
                loose.push(Fact { kind: Kind::Point, topic: String::new(), text: tidy_sentence(&clean.replace('|', " ")) });
            }
            None => {}
        }
    }
    if out.is_empty() {
        out = loose; // plain sentences: better shown than lost
    }
    out.truncate(MAX_FACTS_PER_PART);
    out
}

// ---- words ------------------------------------------------------------------------------------

/// Lower-case words without punctuation ("I'll" stays one word).
fn words(s: &str) -> Vec<String> {
    s.replace('’', "'")
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .map(|w| w.trim_matches('\'').to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

const COMMON: &[&str] = &[
    "the", "and", "but", "for", "with", "that", "this", "was", "were", "are", "is", "it", "its", "in", "on", "at", "to", "of", "an", "be",
    "been", "has", "have", "had", "will", "would", "can", "could", "should", "not", "no", "if", "as", "by", "from", "or", "they", "their",
    "there", "he", "she", "his", "her", "we", "our", "you", "your", "my", "so", "do", "does", "did", "about", "which", "who", "what",
    "when", "some", "any", "all", "one", "also", "more", "than", "then", "up", "out", "just", "discussed", "discussion", "mentioned",
    "suggested", "noted", "regarding", "meeting", "need", "needs", "needed",
];

/// A crude stem, enough to match "ordered" with "ordering".
fn stem(w: &str) -> String {
    let w = w.strip_suffix("'s").unwrap_or(w);
    for e in ["ing", "ied", "ies", "ed", "es", "ly", "s", "e", "y"] {
        if let Some(b) = w.strip_suffix(e).filter(|b| b.chars().count() >= 3) {
            return b.to_string();
        }
    }
    w.to_string()
}

fn content(s: &str) -> HashSet<String> {
    words(s).iter().filter(|w| w.len() > 1 && !COMMON.contains(&w.as_str())).map(|w| stem(w)).collect()
}

/// Lines a fact is usually spread over.
const WINDOW: usize = 6;

/// Index of the line where the best matching stretch for this point starts.
fn locate_topic(text: &str, lines: &[Source]) -> Option<usize> {
    let want = content(text);
    let per_line: Vec<HashSet<String>> = lines.iter().map(|l| content(&l.text).intersection(&want).cloned().collect()).collect();
    let mut best: Option<(usize, usize)> = None;
    for i in (0..lines.len()).filter(|&i| !per_line[i].is_empty()) {
        let hit: HashSet<&String> = per_line[i..(i + WINDOW).min(lines.len())].iter().flatten().collect();
        if best.is_none_or(|(n, _)| hit.len() > n) {
            best = Some((hit.len(), i));
        }
    }
    best.filter(|(n, _)| *n >= 2).map(|(_, i)| i)
}

// ---- decisions and actions --------------------------------------------------------------------

/// The line inside `lines` a fact most looks like, near where `locate_topic` puts it.
fn best_line(text: &str, lines: &[Source]) -> Option<usize> {
    let start = locate_topic(text, lines)?;
    let want = content(text);
    (start..(start + WINDOW).min(lines.len())).rev().max_by_key(|&i| content(&lines[i].text).intersection(&want).count())
}

/// Phrases that contain a cue but settle nothing.
const NOT_A_CUE: &[&str] =
    &["need to know", "have to say", "i'll be honest", "i'm gonna say", "let's see", "we'll see", "we'll figure it out", "we'll decide", "can you imagine", "can you see"];
/// The group settling whatever was just being talked about.
const VOTE_CUES: &[&str] = &["agreed", "we decided", "carried", "seconded", "all in favour", "everyone okay", "everyone happy"];
/// Settles something only if the same line is about it: "let's" and "we'll" are everywhere.
const DECISION_CUES: &[&str] = &[
    "decided to", "motion", "i move", "let's", "we'll", "we will", "we're going to", "we're not", "we are not", "from now on", "stays as", "keep it",
    "we keep", "i'd keep", "hold off", "on hold", "i reckon we", "not yet", "leave it", "will do", "cancelled", "same as",
];
const ACTION_CUES: &[&str] = &[
    "i'll", "i will", "i can", "i'm gonna", "i'm going to", "let me", "we'll", "we will", "can you", "could you", "would you", "can everyone",
    "could everyone", "can someone", "could someone", "somebody", "someone", "need to", "needs to", "have to", "has to", "please", "make sure", "let's",
    "bring", "push it", "will",
];
/// How an action is written; anything else tagged ACTION is an ordinary point.
const JOB_WORDS: &[&str] = &["will", "need to", "needs to", "has to", "have to", "must", "asked", "is to", "are to", "going to"];
const HEDGES: &[&str] = &["might", "may", "maybe", "could", "suggested", "suggestion", "possibly", "perhaps", "unsure", "considering", "thinking"];
const NEGATIONS: &[&str] = &["not", "no", "never", "nobody", "none", "nothing", "without", "neither", "cannot"];

fn has_phrase(text: &str, phrases: &[&str]) -> bool {
    let t = format!(" {} ", words(text).join(" "));
    phrases.iter().any(|p| t.contains(&format!(" {p} ")))
}

fn hedged(text: &str) -> bool {
    has_phrase(text, HEDGES)
}

fn negated(text: &str) -> bool {
    words(text).iter().any(|w| NEGATIONS.contains(&w.as_str()) || w.ends_with("n't"))
}

/// Do people's own words around line `i` contain one of these cues? `about`: the line must also share
/// a word with this text.
fn said_nearby(lines: &[Source], i: usize, cues: &[&str], about: Option<&str>) -> bool {
    let near = &lines[i.saturating_sub(2)..(i + 4).min(lines.len())];
    let want = about.map(content);
    near.iter().filter(|l| want.as_ref().is_none_or(|w| !w.is_disjoint(&content(&l.text)))).any(|l| {
        let mut t = format!(" {} ", words(&l.text).join(" "));
        for n in NOT_A_CUE {
            t = t.replace(&format!(" {n} "), " ");
        }
        has_phrase(&t, cues)
    })
}

const SOMEONE: &[&str] = &["Someone", "Somebody", "A person", "One person", "A staff member", "The speaker"];
const WILL: &[&str] = &["will", "needs to", "need to", "has to", "is going to", "must"];

/// "Someone will print the forms." → "Print the forms." None when the sentence says who (or is
/// worded another way).
fn without_someone(text: &str) -> Option<String> {
    let rest = SOMEONE.iter().find_map(|s| strip_prefix_ci(text, s))?.trim_start();
    let job = WILL.iter().find_map(|w| strip_prefix_ci(rest, w).filter(|r| r.starts_with(' ')))?.trim_start();
    // "Someone will not …", "Someone will be away" aren't jobs written the short way.
    (!job.is_empty() && !["not ", "be ", "have "].iter().any(|x| job.starts_with(x))).then(|| tidy_sentence(job))
}

/// The speaker who offered to do it, if the transcript has speaker labels that say who.
fn offered_by<'a>(text: &str, lines: &'a [Source], i: usize) -> Option<&'a str> {
    const OFFERS: &[&str] = &["i'll", "i will", "i can", "i'm gonna", "i'm going to", "let me"];
    let want = content(text);
    (i.saturating_sub(1)..(i + 3).min(lines.len()))
        .map(|j| &lines[j])
        .find(|l| has_phrase(&l.text, OFFERS) && content(&l.text).intersection(&want).count() >= 2)
        .and_then(|l| l.speaker.as_deref())
        .filter(|s| *s != "Others") // everyone on the far side of a call
}

/// What the fact really is, judged by the transcript, its wording, and who offered to do it ("" = the
/// text says who, or it isn't a job).
fn settle(fact: &Fact, lines: &[Source]) -> (Kind, String, String) {
    let text = fact.text.clone();
    let point = (Kind::Point, text.clone(), String::new());
    if fact.kind == Kind::Point || hedged(&text) {
        return point;
    }
    let Some(i) = best_line(&format!("{} {text}", fact.topic), lines) else { return point };
    // "DECISION: Someone will make a worksheet" is a job.
    let job = without_someone(&text);
    if fact.kind == Kind::Decision && job.is_none() {
        let settled = said_nearby(lines, i, VOTE_CUES, None) || said_nearby(lines, i, DECISION_CUES, Some(&text));
        return if settled { (Kind::Decision, text, String::new()) } else { point };
    }
    let happens = job.is_none() && has_phrase(&text, &["will be"]); // "The toilets will be finished by May."
    if happens || !has_phrase(&text, JOB_WORDS) || !said_nearby(lines, i, ACTION_CUES, None) {
        return point;
    }
    match job {
        Some(job) => {
            let who = match offered_by(&text, lines, i) {
                Some("You") => "you offered".to_string(),
                Some(s) => format!("offered by {s}"),
                None => "owner not confirmed".to_string(),
            };
            (Kind::Action, job, format!(" ({who})"))
        }
        None => (Kind::Action, text, String::new()),
    }
}

fn days(text: &str) -> HashSet<String> {
    words(text).into_iter().map(|w| w.trim_end_matches('s').to_string()).filter(|w| DAYS_AND_MONTHS.contains(&w.as_str())).collect()
}

/// Two facts that say the same thing: most words shared, and no number, day or "not" of the first
/// that the second lacks. (`a` can then be dropped.)
fn covered_by(a: &str, b: &str) -> bool {
    let (ca, cb) = (content(a), content(b));
    ca.len() >= 2
        && ca.intersection(&cb).count() * 4 >= ca.len() * 3
        && number_values(a).is_subset(&number_values(b))
        && days(a).is_subset(&days(b))
        && negated(a) == negated(b)
        && hedged(a) == hedged(b)
}

fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, c) in text.char_indices() {
        if matches!(c, '.' | '?' | '!') && text.as_bytes().get(i + 1).is_none_or(|b| b.is_ascii_whitespace()) {
            out.push(text[start..=i].trim());
            start = i + 1;
        }
    }
    if !text[start..].trim().is_empty() {
        out.push(text[start..].trim());
    }
    out
}

// ---- checks -----------------------------------------------------------------------------------

const SMALL: &[(&str, &str)] = &[
    ("zero", "zero"),
    ("one", "first"),
    ("two", "second"),
    ("three", "third"),
    ("four", "fourth"),
    ("five", "fifth"),
    ("six", "sixth"),
    ("seven", "seventh"),
    ("eight", "eighth"),
    ("nine", "ninth"),
    ("ten", "tenth"),
    ("eleven", "eleventh"),
    ("twelve", "twelfth"),
    ("thirteen", "thirteenth"),
    ("fourteen", "fourteenth"),
    ("fifteen", "fifteenth"),
    ("sixteen", "sixteenth"),
    ("seventeen", "seventeenth"),
    ("eighteen", "eighteenth"),
    ("nineteen", "nineteenth"),
];
const TENS: &[(&str, &str)] = &[
    ("twenty", "twentieth"),
    ("thirty", "thirtieth"),
    ("forty", "fortieth"),
    ("fifty", "fiftieth"),
    ("sixty", "sixtieth"),
    ("seventy", "seventieth"),
    ("eighty", "eightieth"),
    ("ninety", "ninetieth"),
];

fn number_word(w: &str) -> Option<u64> {
    let find = |t: &[(&str, &str)]| t.iter().position(|(a, b)| *a == w || *b == w);
    match w {
        "hundred" => Some(100),
        "thousand" => Some(1000),
        _ => find(SMALL).map(|i| i as u64).or_else(|| find(TENS).map(|i| (i as u64 + 2) * 10)),
    }
}

/// "2,300" → 2300, "12th" → 12, "7C" → 7, "9:30" → 9 and 30 (with the text as written).
fn digit_values(text: &str) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    for tok in text.split_whitespace() {
        let tok = tok.trim_matches(|c: char| !c.is_alphanumeric());
        let joined = tok.replace(',', "");
        let whole = joined.chars().all(|c| c.is_ascii_digit());
        let parts: Vec<&str> = if whole { vec![&joined] } else { tok.split(|c: char| !c.is_alphanumeric()).collect() };
        for p in parts {
            let d: String = p.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(v) = d.parse() {
                out.push((tok.to_string(), v));
            }
        }
    }
    out
}

/// Every number the text says, in digits or words: the single words and the number they make
/// ("four hundred and twelve" gives 4, 100, 12 and 412; "twenty twenty six" also gives 2026).
fn number_values(text: &str) -> HashSet<u64> {
    let mut out: HashSet<u64> = digit_values(text).into_iter().map(|(_, v)| v).collect();
    let w = words(text);
    let mut run: Vec<u64> = Vec::new();
    for (i, x) in w.iter().map(String::as_str).chain([""]).enumerate() {
        if let Some(v) = number_word(x) {
            out.insert(v);
            run.push(v);
            continue;
        }
        if x == "and" && !run.is_empty() && w.get(i + 1).is_some_and(|n| number_word(n).is_some()) {
            continue;
        }
        if run.len() > 1 {
            let (mut total, mut cur) = (0u64, 0u64);
            for &v in &run {
                match v {
                    100 => cur = cur.max(1).saturating_mul(100),
                    1000 => {
                        total = total.saturating_add(cur.max(1).saturating_mul(1000));
                        cur = 0;
                    }
                    _ => cur = cur.saturating_add(v),
                }
            }
            out.insert(total.saturating_add(cur));
            // "sixty two", and years or times said in pairs: "twenty twenty six", "nine thirty".
            let mut groups: Vec<u64> = Vec::new();
            for &v in &run {
                match groups.last_mut() {
                    Some(g) if v < 10 && (20..100).contains(g) && *g % 10 == 0 => *g += v,
                    _ => groups.push(v),
                }
            }
            out.extend(groups.iter().copied());
            out.extend(groups.windows(2).filter(|p| p[0] < 100 && (10..100).contains(&p[1])).map(|p| p[0] * 100 + p[1]));
        }
        run.clear();
    }
    out
}

const DAYS_AND_MONTHS: &[&str] = &[
    "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "january", "february", "april", "june", "july", "august",
    "september", "october", "november", "december",
];
const AGREEMENT: &[&str] = &["agreed", "decided", "decision", "approved", "consensus", "unanimous"];
/// Capitalised words the model adds by itself that aren't anyone's name.
const NOT_NAMES: &[&str] = &["i", "english", "australian", "year", "grade", "term", "week", "pe", "mum", "dad"];

/// What in this point the reader should check: numbers, days and names that this part of the
/// transcript never mentions, and any claim of agreement. `known`: text whose words count as
/// mentioned (speaker names, the meeting title, the teacher's notes).
fn to_check(text: &str, lines: &[Source], known: &str) -> Vec<String> {
    let source = lines.iter().map(|l| l.text.as_str()).chain([known]).collect::<Vec<_>>().join(" . ");
    let have: HashSet<String> = words(&source).iter().map(|w| stem(w)).collect();
    let nums = number_values(&source);
    let is_day = |w: &str| DAYS_AND_MONTHS.contains(&w.trim_end_matches('s'));
    let mut out: Vec<String> = Vec::new();
    out.extend(digit_values(text).into_iter().filter(|(_, v)| *v > 1 && !nums.contains(v)).map(|(shown, _)| shown));
    for s in sentences(text) {
        for (i, tok) in s.split_whitespace().enumerate() {
            let w = tok.trim_matches(|c: char| !c.is_alphanumeric());
            let w = w.strip_suffix("'s").or_else(|| w.strip_suffix("’s")).unwrap_or(w);
            let lower = w.to_lowercase();
            let missing = if is_day(&lower) {
                !have.contains(&stem(&lower))
            } else if let Some(v) = number_word(&lower) {
                // "two items", "first" and "second" are often the model counting.
                v > 2 && !nums.contains(&v)
            } else if AGREEMENT.contains(&lower.as_str()) {
                out.push(format!("“{lower}”"));
                false
            } else {
                // A name: capitalised inside a sentence.
                i > 0
                    && w.chars().next().is_some_and(char::is_uppercase)
                    && w.chars().all(char::is_alphabetic)
                    && !NOT_NAMES.contains(&lower.as_str())
                    && !have.contains(&stem(&lower))
            };
            if missing {
                out.push(w.to_string());
            }
        }
    }
    let mut seen = HashSet::new();
    out.retain(|x| seen.insert(x.clone()));
    out
}

/// The model sometimes adds "pounds" to a plain amount. Removed unless someone said it.
fn drop_invented_currency(text: &str, lines: &[Source]) -> String {
    if lines.iter().any(|l| l.text.contains('£') || words(&l.text).iter().any(|w| w.starts_with("pound"))) {
        return text.to_string();
    }
    text.replace(" pounds", "").replace('£', "")
}

// ---- the minutes ------------------------------------------------------------------------------

/// " [12:34]" or " [1:02:03]".
fn stamp(ms: Option<u64>) -> String {
    let Some(s) = ms.map(|ms| ms / 1000) else { return String::new() };
    if s >= 3600 {
        format!(" [{}:{:02}:{:02}]", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!(" [{:02}:{:02}]", s / 60, s % 60)
    }
}

/// The text without a time at its end ("… [12:34]").
pub fn strip_stamp(text: &str) -> &str {
    let t = text.trim_end();
    match t.strip_suffix(']').and_then(|r| r.rsplit_once('[')) {
        Some((before, time)) if time.contains(':') && time.chars().all(|c| c.is_ascii_digit() || c == ':') => before.trim_end(),
        _ => t,
    }
}

const CHECK_OPEN: &str = " (please check: ";

/// The text without a time and without our "(please check: …)" note at its end.
pub fn strip_check(text: &str) -> &str {
    let t = strip_stamp(text);
    match t.rfind(CHECK_OPEN) {
        Some(i) if t.ends_with(')') => t[..i].trim_end(),
        _ => t,
    }
}

fn tidy_notes(notes: &str) -> Vec<String> {
    notes.lines().map(|l| strip_marker(l).trim_start_matches('#').trim().to_string()).filter(|l| !l.is_empty()).collect()
}

#[derive(Debug, Clone)]
struct Item {
    kind: Kind,
    topic: String,
    text: String,
    who: String,
    check: Vec<String>,
    at: Option<u64>,
}

struct Topic {
    title: String,
    bullets: Vec<String>,
}

/// Collects the facts of one meeting, then the grouping, and writes the Markdown.
#[derive(Default)]
pub struct Minutes {
    items: Vec<Item>,
    topics: Vec<Topic>,
}

fn bullet(text: &str, check: &[String], at: Option<u64>) -> String {
    let check = if check.is_empty() { String::new() } else { format!("{CHECK_OPEN}{})", check.join(", ")) };
    format!("- {text}{check}{}", stamp(at))
}

impl Item {
    fn line(&self) -> String {
        bullet(&format!("{}{}", self.text, self.who), &self.check, self.at)
    }
}

/// The text of a bullet and the facts it cites: "One sentence [1, 4]."
fn cited(line: &str) -> (String, Vec<usize>) {
    let (mut text, mut ids) = (String::new(), Vec::new());
    let mut rest = line;
    while let Some((before, after)) = rest.split_once('[') {
        let Some((inside, tail)) = after.split_once(']') else { break };
        text.push_str(before);
        if !inside.is_empty() && inside.chars().all(|c| c.is_ascii_digit() || c == ',' || c == ' ') {
            ids.extend(inside.split(',').filter_map(|n| n.trim().parse::<usize>().ok()));
        } else {
            text.push_str(&format!("[{inside}]"));
        }
        rest = tail;
    }
    text.push_str(rest);
    (tidy_sentence(&text.replace(" .", ".").replace(" ,", ",")), ids)
}

/// Does the bullet say what these facts say? Same numbers, days, names, "not" and "might"; most of
/// the words of each fact; few words of its own.
fn faithful(text: &str, facts: &[&Item]) -> bool {
    let source: Vec<Source> =
        facts.iter().map(|f| Source { start_ms: None, speaker: None, text: format!("{}. {}", f.topic, f.text) }).collect();
    let all = facts.iter().map(|f| f.text.as_str()).collect::<Vec<_>>().join(" ");
    let with_topics = source.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ");
    let have = words(&with_topics);
    let new_claim = to_check(text, &source, "").iter().any(|c| !have.contains(&c.trim_matches(['“', '”']).to_lowercase()));
    let (mine, theirs) = (content(text), content(&with_topics));
    !new_claim
        && number_values(&all).is_subset(&number_values(text))
        && days(&all).is_subset(&days(text))
        && negated(&all) == negated(text)
        && hedged(&all) == hedged(text)
        && all.matches("(please check)").count() <= text.matches("(please check)").count()
        && mine.difference(&theirs).count() * 3 <= mine.len()
        && facts.iter().all(|f| {
            let c = content(&f.text);
            c.intersection(&mine).count() * 2 >= c.len()
        })
}

impl Minutes {
    /// Adds the model's facts for one part of the transcript. `known`: see `to_check`.
    pub fn add(&mut self, raw: &str, cut: bool, part: &[Source], known: &str) {
        for mut fact in parse(raw, cut) {
            fact.text = drop_invented_currency(&fact.text, part);
            let at = locate_topic(&format!("{} {}", fact.topic, fact.text), part).and_then(|i| part[i].start_ms);
            let mut check = to_check(&fact.text, part, known);
            let (kind, text, who) = settle(&fact, part);
            if kind != Kind::Point {
                check.retain(|c| !c.starts_with('“')); // "decided": the heading already says please confirm
            }
            self.push(Item { kind, topic: fact.topic, text, who, check, at });
        }
    }

    /// Keeps one of two facts that say the same (parts overlap, and the model repeats itself). A
    /// point already said by a decision or an action is dropped too, but never the other way round.
    fn push(&mut self, new: Item) {
        let rank = |k: Kind| if k == Kind::Point { 0 } else { 1 };
        if self.items.iter().any(|old| rank(old.kind) >= rank(new.kind) && covered_by(&new.text, &old.text)) {
            return;
        }
        self.items.retain(|old| rank(old.kind) > rank(new.kind) || !covered_by(&old.text, &new.text));
        self.items.push(new);
    }

    /// Short questions about which words look misheard, a few facts at a time.
    pub fn misheard_prompts(&self) -> Vec<String> {
        self.items.chunks(MISHEARD_BATCH).map(|c| misheard_prompt(&c.iter().map(|i| i.text.as_str()).collect::<Vec<_>>())).collect()
    }

    /// Marks the words the model named "please check". Anything that isn't in a fact is ignored.
    pub fn mark_misheard(&mut self, raw: &str) {
        for l in raw.lines() {
            let l = strip_marker(l).trim_matches(|c: char| !c.is_alphanumeric());
            let l = strip_prefix_ci(l, "the ").unwrap_or(l);
            let w = words(l);
            // One ordinary word ("football") was always a false alarm.
            let ordinary = w.len() == 1 && l.chars().all(|c| !c.is_uppercase());
            if w.is_empty() || w.len() > 5 || ordinary || l.eq_ignore_ascii_case("none") {
                continue;
            }
            for item in self.items.iter_mut().filter(|i| has_phrase(&i.text, &[&w.join(" ")])) {
                if !item.check.iter().any(|c| c == l) {
                    item.check.push(l.to_string());
                }
            }
        }
    }

    fn points(&self) -> Vec<&Item> {
        self.items.iter().filter(|i| i.kind == Kind::Point).collect()
    }

    /// One prompt for each batch of points to group (none for a single point).
    pub fn group_prompts(&self) -> Vec<String> {
        let points = self.points();
        if points.len() < 2 {
            return Vec::new();
        }
        points.chunks(group_size(points.len())).map(group_prompt).collect()
    }

    /// Adds the model's grouping of batch `index` (in the order of `group_prompts`).
    pub fn group(&mut self, index: usize, raw: &str, cut: bool) {
        let points = self.points();
        let size = group_size(points.len());
        let batch: Vec<Item> = points.into_iter().skip(index * size).take(size).cloned().collect();
        let mut lines: Vec<&str> = raw.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        if cut {
            lines.pop();
        }
        let mut used: HashSet<usize> = HashSet::new();
        let mut title = OTHER_TOPIC.to_string();
        for l in lines {
            if l.starts_with('#') || (l.starts_with("**") && l.ends_with("**")) {
                title = l.trim_matches(['#', '*', ' ', ':']).to_string();
                continue;
            }
            let (text, ids) = cited(strip_marker(l));
            let mut ids: Vec<usize> = ids.into_iter().filter(|n| (1..=batch.len()).contains(n)).map(|n| n - 1).collect();
            ids.sort();
            ids.dedup();
            if ids.is_empty() || ids.iter().all(|i| used.contains(i)) {
                continue;
            }
            let facts: Vec<&Item> = ids.iter().map(|&i| &batch[i]).collect();
            if faithful(&text, &facts) {
                let mut check: Vec<String> = Vec::new();
                for c in facts.iter().flat_map(|f| &f.check) {
                    if !check.contains(c) {
                        check.push(c.clone());
                    }
                }
                self.place(&title, bullet(&text, &check, facts.iter().filter_map(|f| f.at).min()));
            } else {
                for &i in ids.iter().filter(|i| !used.contains(i)) {
                    self.place(&title, batch[i].line());
                }
            }
            used.extend(ids);
        }
        for (_, left) in batch.iter().enumerate().filter(|(i, _)| !used.contains(i)) {
            self.place(OTHER_TOPIC, left.line());
        }
    }

    /// Puts a bullet under its topic; a full topic spills into "Other points".
    fn place(&mut self, title: &str, line: String) {
        let first = title.split_whitespace().next().unwrap_or("").to_lowercase();
        let other = ["", "other", "others", "general", "miscellaneous", "additional"].contains(&first.as_str());
        let mut title = if other { OTHER_TOPIC } else { title };
        let find = |s: &Self, t: &str| s.topics.iter().position(|x| x.title.eq_ignore_ascii_case(t));
        if title != OTHER_TOPIC && find(self, title).is_some_and(|i| self.topics[i].bullets.len() >= BULLETS_PER_TOPIC) {
            title = OTHER_TOPIC;
        }
        match find(self, title) {
            Some(i) => self.topics[i].bullets.push(line),
            None => self.topics.push(Topic { title: title.to_string(), bullets: vec![line] }),
        }
    }

    /// `notes`: the teacher's own notes, shown as typed.
    pub fn finish(mut self, template: &Template, notes: Option<&str>) -> String {
        let list = |k: Kind| {
            let l: Vec<String> = self.items.iter().filter(|i| i.kind == k).map(Item::line).collect();
            if l.is_empty() { "None found. Check the transcript if you expected some.".to_string() } else { l.join("\n") }
        };
        let (decisions, actions) = (list(Kind::Decision), list(Kind::Action));
        self.topics.sort_by_key(|t| t.title == OTHER_TOPIC); // stable: "Other points" goes last
        let points = if self.topics.iter().any(|t| t.title != OTHER_TOPIC) {
            self.topics.iter().map(|t| format!("### {}\n{}", t.title, t.bullets.join("\n"))).collect::<Vec<_>>().join("\n\n")
        } else if self.points().is_empty() {
            "No other points were found. Check the transcript.".to_string()
        } else {
            // Not grouped (a single point, or the model didn't manage it).
            let with_topic = |i: &Item| if i.topic.is_empty() { i.text.clone() } else { format!("**{}** — {}", i.topic, i.text) };
            self.points().into_iter().map(|i| bullet(&with_topic(i), &i.check, i.at)).collect::<Vec<_>>().join("\n")
        };
        let mut out = format!("## {DECISIONS_HEADING}\n{decisions}\n\n## {ACTIONS_HEADING}\n{actions}\n\n## {}\n{points}", template.heading);
        if let Some(n) = notes.map(tidy_notes).filter(|n| !n.is_empty()) {
            out.push_str(&format!("\n\n## {NOTES_HEADING}\n"));
            out.push_str(&n.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n"));
        }
        out
    }
}

fn misheard_prompt(texts: &[&str]) -> String {
    format!(
        "These sentences come from a school meeting written down by speech recognition. Sometimes it hears a name or term wrong and writes \
other words that make no sense there, for example \"the Blue Vent app\".\n\n\
Which words below look misheard? Copy each one exactly, one per line, at most 5. Ordinary words and people's names are fine, so leave them \
out. If nothing looks misheard, write NONE.\n\nSentences:\n- {}",
        texts.join("\n- ")
    )
}

/// Even batches of at most `GROUP_MAX`.
fn group_size(points: usize) -> usize {
    points.div_ceil(points.div_ceil(GROUP_MAX).max(1)).max(1)
}

fn group_prompt(facts: &[&Item]) -> String {
    let list: String = facts
        .iter()
        .enumerate()
        .map(|(i, f)| if f.topic.is_empty() { format!("{}. {}\n", i + 1, f.text) } else { format!("{}. {}: {}\n", i + 1, f.topic, f.text) })
        .collect();
    format!(
        "Below are numbered facts from one meeting. Some say the same thing twice. Turn them into short minutes, grouped by topic.\n\n\
Write it like this:\n## Topic\n- One sentence. [1, 4]\n\n\
Rules:\n\
- Put facts about the same thing under one topic, even if they are far apart in the list.\n\
- Write 1 to {BULLETS_PER_TOPIC} bullets for each topic. Join facts that say the same thing into one bullet.\n\
- End every bullet with the numbers of the facts it comes from, in square brackets. Use every fact.\n\
- Keep the days, numbers, names and reasons exactly as they are. Keep \"suggested\", \"might\" and \"not\". Keep (please check).\n\
- Add nothing that is not in the facts.\n\nFacts:\n{}",
        list.trim_end()
    )
}

/// Minutes split for an edit tool: what comes before the sections it may reword, those sections, and
/// what comes after. Decisions, action items and the teacher's own notes are never reworded.
pub fn split_for_rewrite(markdown: &str) -> (String, String, String) {
    let (mut before, mut open, mut after) = (Vec::new(), Vec::new(), Vec::new());
    let mut keep = false;
    for l in markdown.lines() {
        if let Some(h) = l.trim().strip_prefix("## ") {
            keep = [DECISIONS_HEADING, ACTIONS_HEADING, NOTES_HEADING, OLD_TASKS_HEADING].contains(&h.trim());
        }
        match (keep, open.is_empty()) {
            (false, _) => open.push(l),
            (true, true) => before.push(l),
            (true, false) => after.push(l),
        }
    }
    let join = |v: Vec<&str>| v.join("\n").trim().to_string();
    (join(before), join(open), join(after))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates;

    fn src(lines: &[&str]) -> Vec<Source> {
        lines.iter().enumerate().map(|(i, t)| Source { start_ms: Some(i as u64 * 10_000), speaker: None, text: t.to_string() }).collect()
    }

    fn count(s: &str) -> usize {
        s.split_whitespace().count()
    }

    #[test]
    fn lines_keep_their_breaks_and_long_ones_are_split() {
        let long = "We talked about the hall today. ".repeat(60);
        let lines = [
            Line { start_ms: Some(0), speaker: None, text: "First the carnival." },
            Line { start_ms: Some(1000), speaker: None, text: "Yeah." },
            Line { start_ms: Some(2000), speaker: None, text: "It's on Thursday." },
            Line { start_ms: Some(3000), speaker: Some("You"), text: &long },
        ];
        let s = source_lines(&lines);
        assert!(text_of(&s).starts_with("First the carnival.\nIt's on Thursday.\nYou: We talked"));
        assert!(s.len() > 4 && s.iter().all(|l| count(&l.text) <= MAX_LINE_WORDS));
        assert_eq!(text_of(&s).matches("You: ").count(), 1, "label only when the speaker changes");
    }

    #[test]
    fn parts_are_even_cover_everything_and_overlap() {
        let s = src(&["one two three four"; 41]); // 5 each = 205
        let r = split(&s, 100, &count);
        assert_eq!(r.len(), 3);
        assert_eq!((r[0].start, r.last().unwrap().end), (0, 41));
        assert!(r.windows(2).all(|w| w[1].start == w[0].end - OVERLAP));
        assert!(r.iter().all(|x| x.len() >= 12), "no tiny last part: {r:?}");
        assert_eq!(split(&s[..2], 100, &count), vec![0..2]);
        assert!(split(&[], 100, &count).is_empty());
    }

    #[test]
    fn parts_grow_with_the_meeting() {
        assert_eq!((part_tokens(300), part_tokens(3_000), part_tokens(13_000)), (PART_MIN, 500, PART_MAX));
    }

    #[test]
    fn reads_the_layouts_the_model_has_used() {
        let raw = "Here are the 5 most important facts from the transcript:\n\n\
DECISION | Soft drink | Soft drink comes off the menu from term four.\n\
**ACTION** | Forms | someone will print the forms\n\
- KIND | Reading | Sofia's reading is at level eighteen.\n\
SUGGESTION | Van | Someone suggested a coffee van.\n\
DATE: Next meeting | The next meeting is on the ninth.\n\
RESULT | Energy test | The results from the energy test were discussed.\n\
CONCERN | Roof | The roof in block C is";
        let f = parse(raw, true);
        assert_eq!(f.iter().map(|f| f.kind).collect::<Vec<_>>(), [Kind::Decision, Kind::Action, Kind::Point, Kind::Point, Kind::Point]);
        assert_eq!(f[1].text, "Someone will print the forms.");
        assert_eq!((f[4].topic.as_str(), f[4].text.as_str()), ("Next meeting", "The next meeting is on the ninth."));
        assert_eq!(parse("The group talked about the hall floor.", false).len(), 1, "no layout: shown rather than lost");
        for nothing in ["", "ACTION |", "é", "**", "|", "DATE"] {
            assert!(parse(nothing, false).is_empty(), "{nothing}");
        }
    }

    fn settled(kind: Kind, topic: &str, text: &str, lines: &[&str]) -> (Kind, String, String) {
        settle(&Fact { kind, topic: topic.into(), text: text.into() }, &src(lines))
    }

    #[test]
    fn decisions_need_words_that_settle_something() {
        let canteen = ["The committee wants soft drink off the menu", "I move that we take soft drink off the menu from term four", "Seconded", "Carried"];
        assert_eq!(settled(Kind::Decision, "Soft drink", "Soft drink comes off the menu from term four.", &canteen).0, Kind::Decision);
        let price = ["let's do that thing first", "so the publisher is putting the price up to fifty two dollars a book", "from what", "from forty one", "that's ridiculous"];
        assert_eq!(settled(Kind::Decision, "Textbook", "The publisher is putting the price of a book up to fifty two dollars.", &price).0, Kind::Point);
        assert_eq!(settled(Kind::Decision, "Soft drink", "It was suggested to take soft drink off the menu.", &canteen).0, Kind::Point);
    }

    #[test]
    fn actions_say_who_only_when_the_transcript_does() {
        let l = ["The forms are on paper", "I'll print the forms and put them in your pigeon holes tomorrow", "Thanks"];
        let text = "Someone will print the forms and put them in the pigeon holes tomorrow.";
        let want = "Print the forms and put them in the pigeon holes tomorrow.";
        assert_eq!(settled(Kind::Action, "Forms", text, &l), (Kind::Action, want.into(), " (owner not confirmed)".into()));
        assert_eq!(settled(Kind::Decision, "Forms", text, &l).0, Kind::Action, "a job, whatever the model called it");
        let mut s = src(&l);
        s[1].speaker = Some("Ms Lee".into());
        let fact = Fact { kind: Kind::Action, topic: "Forms".into(), text: text.into() };
        assert!(settle(&fact, &s).2.ends_with("(offered by Ms Lee)"));
        s[1].speaker = Some("Others".into());
        assert!(settle(&fact, &s).2.ends_with("(owner not confirmed)"));
        // Something that happened, or might, isn't a job.
        let did = ["I did it three times a week with a group of eight"];
        assert_eq!(settled(Kind::Action, "Reading", "Someone did it three times a week with a group of eight.", &did).0, Kind::Point);
        let toilets = ["The toilets will be finished by the end of the month", "I will let you know"];
        assert_eq!(settled(Kind::Action, "Toilets", "The toilets will be finished by the end of the month.", &toilets).0, Kind::Point);
        assert_eq!(settled(Kind::Action, "Forms", "Someone might print the forms tomorrow.", &l).0, Kind::Point);
    }

    fn with_points(texts: &[(&str, &str)]) -> Minutes {
        let mut m = Minutes::default();
        for (i, (topic, text)) in texts.iter().enumerate() {
            m.push(Item { kind: Kind::Point, topic: topic.to_string(), text: text.to_string(), who: String::new(), check: vec![], at: Some(i as u64 * 60_000) });
        }
        m
    }

    #[test]
    fn repeated_facts_are_kept_once() {
        let m = with_points(&[
            ("Forms", "Medical forms will be on paper this year."),
            ("Forms", "Medical forms will be on paper this year because the site wants them."),
            ("Forms", "Medical forms will be on paper."),
            ("Average", "The average was sixty two."),
            ("Average", "The average was fifty five."),
        ]);
        let t: Vec<&str> = m.items.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(t, ["Medical forms will be on paper this year because the site wants them.", "The average was sixty two.", "The average was fifty five."]);
    }

    #[test]
    fn grouping_joins_facts_but_cannot_change_or_lose_them() {
        let mut m = with_points(&[
            ("Carnival", "The carnival moved to Thursday because the oval is being resurfaced."),
            ("Carnival", "The carnival is no longer on Friday."),
            ("Bus", "The bus leaves at nine."),
            ("Hall", "The hall is not free on Monday."),
            ("Printer", "The printer upstairs is broken again."),
        ]);
        let p = m.group_prompts();
        assert!(p.len() == 1 && p[0].ends_with("5. Printer: The printer upstairs is broken again."));
        m.group(
            0,
            "## Sports Carnival\n- The carnival moved to Thursday, no longer Friday, because the oval is being resurfaced [1, 2].\n\n\
## Transport\n- The bus leaves at ten. [3]\n- The hall is free on Monday. [4]\n- The trip is fun. [9]",
            false,
        );
        let md = m.finish(templates::by_id(None), None);
        assert!(
            md.contains("### Sports Carnival\n- The carnival moved to Thursday, no longer Friday, because the oval is being resurfaced. [00:00]\n"),
            "{md}"
        );
        assert!(md.contains("- The bus leaves at nine. [02:00]") && !md.contains("at ten"), "{md}");
        assert!(md.contains("- The hall is not free on Monday. [03:00]") && !md.contains("fun"), "{md}");
        assert!(md.ends_with("### Other points\n- The printer upstairs is broken again. [04:00]"), "{md}");
    }

    #[test]
    fn topics_hold_three_bullets_and_long_lists_go_in_batches() {
        let names = ["roof", "bus", "hall", "oval", "canteen"];
        let texts: Vec<String> = names.iter().map(|n| format!("The {n} needs fixing soon.")).collect();
        let mut m = with_points(&texts.iter().map(|t| ("", t.as_str())).collect::<Vec<_>>());
        let raw: String = texts.iter().enumerate().map(|(i, t)| format!("- {t} [{}]\n", i + 1)).collect();
        m.group(0, &format!("## Repairs\n{raw}"), false);
        let md = m.finish(templates::by_id(None), None);
        let (repairs, other) = md.split_once("### Other points").unwrap();
        assert_eq!((repairs.matches("needs fixing").count(), other.matches("needs fixing").count()), (3, 2));
        assert_eq!((group_size(60), group_size(61), group_size(150), group_size(0)), (60, 31, 50, 1));
    }

    #[test]
    fn misheard_words_are_marked_only_where_they_are() {
        let mut m = with_points(&[("Kits", "The snow tell sense kits are still in the box."), ("Bus", "The bus leaves at nine.")]);
        assert!(m.misheard_prompts()[0].ends_with("- The snow tell sense kits are still in the box.\n- The bus leaves at nine."));
        m.mark_misheard("The snow tell sense kits\nBlue Vent app\n- \"snow tell sense kits\"\nNONE\nthe\nbus");
        let md = m.finish(templates::by_id(None), None);
        assert!(md.contains("in the box. (please check: snow tell sense kits) [00:00]") && md.matches("please check:").count() == 1, "{md}");
    }

    #[test]
    fn unclear_words_stay_marked() {
        let mut m = with_points(&[("App", "Students use the Olive Er (please check) app."), ("Bus", "The bus leaves at nine.")]);
        m.group(0, "## App\n- Students use the Oliver app. [1]\n## Bus\n- The bus leaves at nine. [2]", false);
        let md = m.finish(templates::by_id(None), None);
        assert!(md.contains("Olive Er (please check) app.") && !md.contains("Oliver app"), "{md}");
    }

    #[test]
    fn numbers_match_however_they_are_written() {
        let s = src(&[
            "Enrolments are four hundred and twelve",
            "the trivia night raised two thousand three hundred",
            "on the twelfth at six oh five",
            "in twenty twenty six, sixty two per cent",
        ]);
        for ok in ["There are 412 enrolled.", "It raised $2,300.", "It is on the 12th at 6:05.", "The average in 2026 was 62%.", "It raised two thousand three hundred."] {
            assert_eq!(to_check(ok, &s, ""), Vec::<String>::new(), "{ok}");
        }
        assert_eq!(to_check("There are 421 enrolled and forty left.", &s, ""), ["421", "forty"]);
    }

    #[test]
    fn a_currency_nobody_said_is_removed() {
        let s = src(&["the building fund is at forty one thousand"]);
        assert_eq!(drop_invented_currency("The fund holds forty-one thousand pounds.", &s), "The fund holds forty-one thousand.");
        let s = src(&["it weighs ten pounds"]);
        assert_eq!(drop_invented_currency("It weighs ten pounds.", &s), "It weighs ten pounds.");
    }

    #[test]
    fn days_names_and_agreement_are_marked() {
        let s = src(&["Dana can do first aid on Thursday", "leo's writing is better"]);
        assert!(to_check("On Thursday, Dana will help. Leo is improving.", &s, "").is_empty());
        assert_eq!(to_check("It is on Friday and Priya will help.", &s, ""), ["Friday", "Priya"]);
        assert!(to_check("It seems Priya will help.", &s, "Ask Priya").is_empty(), "known from the notes");
        assert_eq!(to_check("It was agreed that Dana will help.", &s, ""), ["“agreed”"]);
    }

    #[test]
    fn minutes_have_times_checks_and_the_teachers_notes() {
        let s = src(&["Hello all", "The sports carnival moved to Thursday the twelfth", "because the oval is being resurfaced"]);
        let mut m = Minutes::default();
        m.add("CHANGE | Sports carnival | The carnival moved to Friday because the oval is being resurfaced.", false, &s, "");
        let md = m.finish(templates::by_id(None), Some("# Jobs\n- ask Priya\n\n* bus"));
        let none = "None found. Check the transcript if you expected some.";
        assert_eq!(
            md,
            format!(
                "## {DECISIONS_HEADING}\n{none}\n\n## {ACTIONS_HEADING}\n{none}\n\n## Key points\n\
- **Sports carnival** — The carnival moved to Friday because the oval is being resurfaced. (please check: Friday) [00:10]\n\n\
## {NOTES_HEADING}\n- Jobs\n- ask Priya\n- bus"
            )
        );
        assert_eq!(strip_check("It moved to Friday. (please check: Friday) [00:10]"), "It moved to Friday.");
        assert_eq!(strip_stamp("Room [Year 4]"), "Room [Year 4]");
        assert_eq!(strip_stamp("[inaudible: yes]"), "[inaudible: yes]");
        let (before, open, after) = split_for_rewrite(&md);
        assert!(before.starts_with("## Decisions") && before.contains("## Action items"));
        assert!(open.starts_with("## Key points") && open.ends_with("[00:10]"));
        assert!(after.starts_with("## From your notes") && after.ends_with("- bus"));
        let (before, open, after) = split_for_rewrite(&format!("## Key points\n- Bus\n\n## {OLD_TASKS_HEADING}\n- \"I'll do it\""));
        assert!(before.is_empty() && open == "## Key points\n- Bus" && after.ends_with("I'll do it\""), "minutes from 0.8.0");
    }

    #[test]
    fn prompt_says_what_kind_of_meeting_it_is() {
        for t in templates::TEMPLATES {
            let p = prompt("hello\n", t, false);
            assert!(p.contains(t.focus) && p.contains("DECISION =") && p.contains("---\nhello\n---\n"));
            assert_eq!(p.contains("Never write the name of a student") && p.contains("no student names"), !t.about_student);
        }
        assert!(prompt("x", templates::by_id(None), true).contains("notes a teacher typed"));
    }
}

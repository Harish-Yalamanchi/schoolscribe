//! Minutes written section by section.
//!
//! The model reads the meeting in parts of about 1,800 tokens (line breaks kept) and writes one line
//! per topic, plus the exact words where someone took on a job or something was settled. Code does
//! the rest, so the model never sees its own notes again and can't turn them into decisions:
//!
//! - **Quotes** are kept only if those words really are in that part of the transcript, and only if
//!   they sound like a commitment or a decision. They are shown as "possible" tasks and decisions,
//!   in the speaker's own words: the app never says who owns a task or what was decided. Plain
//!   offers the model skipped ("I'll ring the bus company") are added by code.
//! - **Times:** each point ends with `[mm:ss]`, the place in the transcript it best matches.
//! - **Please check:** numbers, days and names that don't appear in that part of the transcript, and
//!   any claim that something was agreed, are marked for the reader.
//!
//! Tried and left out: comparing "not" between a point and the transcript. On the saved test output
//! it was mostly false alarms. A changed meaning can still get through, which is why the app says the
//! minutes are a draft.

use std::collections::HashSet;
use std::ops::Range;

use crate::prepare::{self, Line};
use crate::templates::Template;

pub const TASKS_HEADING: &str = "Possible tasks and decisions (please confirm)";
pub const NOTES_HEADING: &str = "From your notes";
pub const SECTION_TOKENS: usize = 1800;
/// Lines repeated at the start of the next part, so a topic isn't cut in half.
const OVERLAP: usize = 3;
pub const SECTION_MAX_NEW: usize = 700;
/// What one part usually takes to write (for the estimate and the progress bar).
pub const SECTION_TYPICAL_NEW: usize = 500;
/// Prompt around each part, in tokens, roughly.
pub const SECTION_OVERHEAD: usize = 260;
/// Kept per part even if the model writes more than it was asked for.
const MAX_TOPICS_PER_SECTION: usize = 10;

/// Asked for in each part. With 5, a long test meeting lost everything from 47 to 54 minutes.
const TOPICS_PER_PART: usize = 8;
const MAX_TASKS: usize = 12;
/// A longer transcript line (an imported file can be one paragraph) is split on sentences.
const MAX_LINE_WORDS: usize = 120;
/// A longer quote keeps only its sentence that sounds most like a task or decision.
const LONG_QUOTE_WORDS: usize = 30;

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
        "Below are notes a teacher typed during a meeting. Write minutes from them."
    } else {
        "Below is part of a meeting, written down by speech recognition, so some words are wrong. Write minutes for this part."
    };
    let focus = if template.focus.is_empty() { String::new() } else { format!(" {}", template.focus) };
    format!(
        "{what}{focus}\n\n\
First write one line for each topic, at most {TOPICS_PER_PART}. Include every topic, also the small ones near the end:\n\
TOPIC: **name of the topic** — one or two plain sentences with what was said about it, including days, numbers and problems. \
Never write only that it was discussed. \
If something was only an idea, say it was suggested. If an idea was turned down, say so.\n\n\
Then copy the exact words where someone took on a job or the group settled something, at most 4:\n\
SAID: \"exact words from the transcript\"\n\n\
Leave out greetings, jokes, gossip and anything that doesn't make sense. Don't guess who was speaking. \
If nobody took on a job, write no SAID lines.\n\nTranscript:\n---\n{}\n---",
        text.trim_end()
    )
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    /// (title, text)
    pub topics: Vec<(String, String)>,
    pub said: Vec<String>,
}

const SEPARATORS: &[char] = &['—', '–', '-', ':', '*', ' '];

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

/// Title and text of a topic line, with or without "TOPIC:" (the model often leaves it out).
fn topic_line(line: &str) -> Option<(String, String)> {
    let label = ["**TOPIC:**", "**TOPIC**:", "TOPIC:"].iter().find_map(|p| strip_prefix_ci(line, p));
    let l = label.unwrap_or(line).trim();
    let (title, text) = if let Some((t, r)) = l.strip_prefix("**").and_then(|r| r.split_once("**")) {
        (strip_prefix_ci(t, "TOPIC:").unwrap_or(t), r)
    } else if label.is_some() {
        [" — ", " – ", ": ", " - "].iter().find_map(|s| l.split_once(s))?
    } else {
        return None;
    };
    let mut title = title.trim().trim_end_matches(':').trim();
    // The model sometimes copies our placeholder: "**Short title: Lunch breaks**".
    for label in ["name of the topic", "short title", "topic"] {
        if let Some(r) = strip_prefix_ci(title, label).filter(|r| r.is_empty() || r.starts_with(':')) {
            title = r.trim_start_matches(':').trim();
        }
    }
    let text = text.trim_start_matches(SEPARATORS).replace("**", "");
    (!title.is_empty() || !text.trim().is_empty()).then(|| (title.to_string(), text.trim().to_string()))
}

/// Reads the model's answer. `cut`: it ran out of room, so an unfinished last line is dropped.
pub fn parse(raw: &str, cut: bool) -> Parsed {
    let mut lines: Vec<&str> = raw.lines().map(strip_marker).filter(|l| !l.is_empty()).collect();
    if cut && lines.last().is_some_and(|l| !l.ends_with(['.', '!', '?', '"', '”'])) {
        lines.pop();
    }
    let mut p = Parsed::default();
    let mut loose: Vec<(String, String)> = Vec::new();
    let mut pending: Option<String> = None;
    for l in lines {
        if let Some(q) = strip_prefix_ci(l.trim_start_matches('*'), "SAID").filter(|q| q.trim_start_matches('*').starts_with(':')) {
            pending = None;
            let q = q.trim_matches(|c: char| c.is_whitespace() || "*:\"“”".contains(c));
            if !q.is_empty() {
                p.said.push(q.to_string());
            }
        } else if let Some((title, text)) = topic_line(l) {
            pending = None;
            if text.split_whitespace().count() >= 3 {
                p.topics.push((title, text));
            } else {
                // "**Title**" on its own: its text may be on the next line.
                pending = Some(title);
            }
        } else if !l.ends_with(':') && !l.starts_with('#') && !l.starts_with("---") && l.split_whitespace().count() >= 4 {
            let text = l.replace("**", "");
            match pending.take() {
                Some(title) => p.topics.push((title, text)),
                None => loose.push((String::new(), text)),
            }
        }
    }
    if p.topics.is_empty() {
        p.topics = loose; // plain sentences: better shown than lost
    }
    p.topics.truncate(MAX_TOPICS_PER_SECTION);
    p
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

/// Index of the line where the best matching stretch for this point starts.
fn locate_topic(text: &str, lines: &[Source]) -> Option<usize> {
    const WINDOW: usize = 6;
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

/// The quote without a speaker label the model copied ("Ms Lee: I'll do it").
fn without_label<'a>(quote: &'a str, lines: &[Source]) -> &'a str {
    match quote.split_once(": ") {
        Some((who, rest)) if lines.iter().any(|l| l.speaker.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(who.trim()))) => rest,
        _ => quote,
    }
}

/// Index of the line where these exact words start (ignoring case and punctuation).
fn locate_quote(quote: &str, lines: &[Source]) -> Option<usize> {
    let q = words(quote);
    if q.len() < 3 {
        return None;
    }
    let all: Vec<(String, usize)> = lines.iter().enumerate().flat_map(|(i, l)| words(&l.text).into_iter().map(move |w| (w, i))).collect();
    all.windows(q.len()).find(|w| w.iter().zip(&q).all(|((a, _), b)| a == b)).map(|w| w[0].1)
}

// ---- tasks and decisions ----------------------------------------------------------------------

/// Someone taking on a job, or the group settling something.
const STRONG: &[&str] = &[
    "i'll", "i will", "i can do", "i can ask", "i'm gonna", "i'm going to", "we'll", "we will", "let's", "agreed", "we decided", "i move that",
    "carried", "seconded", "stays as", "keep it", "we keep", "i'd keep",
];
/// Wording that often goes with a job or a rule.
const WEAK: &[&str] = &[
    "i can", "due", "shall we", "could you", "could everyone", "could someone", "can you", "can everyone", "can someone", "have to", "need to",
    "needs to", "get one", "get two", "get three", "will do", "by monday", "by tuesday", "by wednesday", "by thursday", "by friday", "by next",
    "put in", "all in favour", "hold off",
];
/// Phrases that contain a cue but aren't a task.
const NOT_A_TASK: &[&str] = &["need to know", "have to say", "i'll be honest", "i'm gonna say", "let's see", "i can imagine", "i can see", "we'll see", "we'll figure it out"];

/// 2 = a clear commitment or decision, 1 = might be one, 0 = neither.
fn strength(text: &str) -> u8 {
    let mut t = format!(" {} ", words(text).join(" "));
    for n in NOT_A_TASK {
        t = t.replace(&format!(" {n} "), " ");
    }
    let has = |cues: &[&str]| cues.iter().any(|c| t.contains(&format!(" {c} ")));
    if has(STRONG) {
        2
    } else if has(WEAK) {
        1
    } else {
        0
    }
}

const OFFERS: &[&str] = &["i'll", "i will", "we'll", "we will", "i can", "i'm gonna", "i'm going to"];
const JOBS: &[&str] = &[
    "add", "arrange", "ask", "book", "bring", "buy", "call", "chase", "check", "collect", "contact", "cover", "do", "draft", "email", "find",
    "fix", "follow", "get", "help", "introduce", "invite", "let", "make", "meet", "message", "order", "organise", "print", "prepare", "put",
    "renew", "ring", "run", "send", "set", "share", "speak", "talk", "tell", "update", "upload", "write",
];

/// A plain offer to do a job: "I'll" (or "we'll", "I can"…) straight before a job word, in a sentence
/// long enough to say what the job is.
fn is_offer(sentence: &str) -> bool {
    let w = words(sentence);
    let t = format!(" {} ", w.join(" "));
    w.len() >= 5 && !sentence.ends_with('?') && OFFERS.iter().any(|o| t.split(&format!(" {o} ")).skip(1).any(|r| r.split(' ').next().is_some_and(|v| JOBS.contains(&v))))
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

/// A long quote cut down to its strongest sentence (still the exact words).
fn shorten(quote: &str) -> &str {
    if quote.split_whitespace().count() <= LONG_QUOTE_WORDS {
        return quote;
    }
    let s = sentences(quote);
    let top = s.iter().map(|x| strength(x)).max().unwrap_or(0);
    s.into_iter().find(|x| strength(x) == top && words(x).len() >= 3).unwrap_or(quote)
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

struct Task {
    line: usize,
    strength: u8,
    text: String,
}

/// Collects the parts of one meeting and writes the Markdown.
#[derive(Default)]
pub struct Minutes {
    topics: Vec<String>,
    tasks: Vec<Task>,
}

impl Minutes {
    /// Adds the model's answer for the part `range` of `lines`.
    pub fn add(&mut self, raw: &str, cut: bool, lines: &[Source], range: Range<usize>, known: &str) {
        let part = &lines[range.clone()];
        let parsed = parse(raw, cut);
        for (title, text) in parsed.topics {
            let text = drop_invented_currency(&text, part);
            let at = stamp(locate_topic(&format!("{title} {text}"), part).and_then(|i| part[i].start_ms));
            let check = to_check(&text, part, known);
            let check = if check.is_empty() { String::new() } else { format!("{CHECK_OPEN}{})", check.join(", ")) };
            let title = if title.is_empty() { String::new() } else { format!("**{title}** — ") };
            self.topics.push(format!("- {title}{text}{check}{at}"));
        }
        for quote in &parsed.said {
            let quote = shorten(without_label(quote, part));
            let strength = strength(quote);
            let Some(i) = locate_quote(quote, part).filter(|_| strength > 0) else { continue };
            let line = range.start + i;
            // The overlap can give the same words twice.
            if self.tasks.iter().any(|t| t.line == line) {
                continue;
            }
            let who = part[i].speaker.as_deref().map(|s| format!(" — {s}")).unwrap_or_default();
            self.tasks.push(Task { line, strength: strength + 1, text: format!("- \"{quote}\"{who}{}", stamp(part[i].start_ms)) });
        }
        // Offers the model skipped. Ranked below its own clear ones if the list gets too long.
        for (i, l) in part.iter().enumerate() {
            let line = range.start + i;
            let Some(quote) = sentences(&l.text).into_iter().find(|q| is_offer(q)) else { continue };
            let have = words(quote).join(" ");
            if self.tasks.iter().any(|t| t.line == line || words(&t.text).join(" ").contains(&have)) {
                continue;
            }
            let who = l.speaker.as_deref().map(|s| format!(" — {s}")).unwrap_or_default();
            self.tasks.push(Task { line, strength: 2, text: format!("- \"{quote}\"{who}{}", stamp(l.start_ms)) });
        }
    }

    /// `notes`: the teacher's own notes, shown as typed.
    pub fn finish(mut self, template: &Template, notes: Option<&str>) -> String {
        if self.tasks.len() > MAX_TASKS {
            self.tasks.sort_by_key(|t| std::cmp::Reverse(t.strength)); // stable: earlier ones first
            self.tasks.truncate(MAX_TASKS);
        }
        self.tasks.sort_by_key(|t| t.line);
        let tasks: Vec<String> = self.tasks.into_iter().map(|t| t.text).collect();
        let or = |v: Vec<String>, none: &str| if v.is_empty() { none.to_string() } else { v.join("\n") };
        let mut out = format!(
            "## {}\n{}\n\n## {TASKS_HEADING}\n{}",
            template.heading,
            or(self.topics, "No clear topics were found. Check the transcript."),
            or(tasks, "None found. Check the transcript if you expected some."),
        );
        if let Some(n) = notes.map(tidy_notes).filter(|n| !n.is_empty()) {
            out.push_str(&format!("\n\n## {NOTES_HEADING}\n"));
            out.push_str(&n.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n"));
        }
        out
    }
}

/// Splits minutes into the part an edit tool may reword, and the part it must not touch (exact
/// quotes and the teacher's own notes).
pub fn split_for_rewrite(markdown: &str) -> (String, String) {
    let (mut open, mut fixed, mut keep) = (Vec::new(), Vec::new(), false);
    for l in markdown.lines() {
        if let Some(h) = l.trim().strip_prefix("## ") {
            keep = [TASKS_HEADING, NOTES_HEADING].contains(&h.trim());
        }
        if keep { fixed.push(l) } else { open.push(l) }
    }
    (open.join("\n").trim().to_string(), fixed.join("\n").trim().to_string())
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
    fn reads_every_layout_the_model_has_used() {
        let raw = "Here are the minutes based on the transcript:\n\n**Short Topics:**\n\n\
TOPIC: **Carnival** — Moved to Thursday the twelfth.\n\
**TOPIC: Roster** — The new roster starts on Monday.\n\
* **Hall Booking:** Dana asked for a date.\n\
**Goal 1: Card use** — Noor uses the card most days.\n\
TOPIC: Printer — It is broken again.\n\
**Reports**\nDrafts are due on the twentieth.\n\n\
SAID: \"I'll do it.\"\n**SAID:** “Get two then.”\n- SAID: \"cut off here and";
        let p = parse(raw, true);
        let titles: Vec<&str> = p.topics.iter().map(|t| t.0.as_str()).collect();
        assert_eq!(titles, ["Carnival", "Roster", "Hall Booking", "Goal 1: Card use", "Printer", "Reports"]);
        assert_eq!(p.topics[2].1, "Dana asked for a date.");
        assert_eq!(p.topics[5].1, "Drafts are due on the twentieth.");
        assert_eq!(p.said, ["I'll do it.", "Get two then."]);
        let p = parse("**Short Title: Lunch breaks** — Staff want a full half hour.\n**Short Title** — Mia has come a long way.", false);
        assert_eq!(p.topics[0].0, "Lunch breaks");
        assert_eq!(p.topics[1], (String::new(), "Mia has come a long way.".to_string()));
        // No layout at all: shown rather than lost.
        assert_eq!(parse("The group talked about the hall floor.", false).topics.len(), 1);
        for nothing in ["", "TOPIC:", "é", "**", "SAID:"] {
            assert_eq!(parse(nothing, false), Parsed::default(), "{nothing}");
        }
    }

    #[test]
    fn only_real_quotes_that_sound_like_a_job_are_listed() {
        let s = src(&["We want a first aid person.", "I can do first aid, I'll renew", "my certificate before then.", "The printer is broken.", "Get two then."]);
        let raw = "SAID: \"I'll renew my certificate before then\"\nSAID: \"I'll book the bus on Friday\"\nSAID: \"The printer is broken.\"\nSAID: \"Get two then.\"";
        let mut m = Minutes::default();
        m.add(raw, false, &s, 0..5, "");
        m.add("SAID: \"Get two then.\"", false, &s, 2..5, ""); // the overlap again
        let md = m.finish(templates::by_id(None), None);
        assert!(md.contains("- \"I'll renew my certificate before then\" [00:10]"), "{md}");
        assert!(md.contains("- \"Get two then.\" [00:40]") && md.matches("Get two").count() == 1);
        assert!(!md.contains("bus") && !md.contains("printer"));
        assert_eq!(strength("I'm gonna say that."), 0);
        assert_eq!(strength("Okay, I move that long pants are an option."), 2);
    }

    #[test]
    fn long_quotes_keep_the_sentence_that_matters_and_lists_are_capped() {
        let q = format!("{} I'll send the list on Monday. And that was it really.", "So there was a lot of talk about the thing. ".repeat(4));
        assert_eq!(shorten(&q), "I'll send the list on Monday.");
        let texts: Vec<String> =
            (0..20).map(|i| if i == 19 { "I'll ring the bus company".into() } else { format!("you have to do job number {i}") }).collect();
        let s = src(&texts.iter().map(String::as_str).collect::<Vec<_>>());
        let raw: String = texts.iter().map(|t| format!("SAID: \"{t}\"\n")).collect();
        let mut m = Minutes::default();
        m.add(&raw, false, &s, 0..20, "");
        let md = m.finish(templates::by_id(None), None);
        assert_eq!(md.matches("- \"").count(), MAX_TASKS);
        assert!(md.contains("ring the bus company"), "clear commitments are kept first");
    }

    #[test]
    fn plain_offers_the_model_skipped_are_added_once() {
        let s = src(&["Nice day. I'll ring the bus company about the front seat. Okay.", "I'll get there", "I'll be honest with you about that", "Should I say I'll email the parents?", "and we'll meet again in six weeks"]);
        let mut m = Minutes::default();
        m.add("", false, &s, 0..5, "");
        m.add("", false, &s, 0..5, "");
        let md = m.finish(templates::by_id(None), None);
        assert!(md.contains("- \"I'll ring the bus company about the front seat.\" [00:00]") && md.contains("- \"and we'll meet again in six weeks\" [00:40]"), "{md}");
        assert_eq!(md.matches("- \"").count(), 2, "{md}");
    }

    #[test]
    fn speakers_come_from_the_transcript_not_the_model() {
        let s = vec![Source { start_ms: Some(3_725_000), speaker: Some("Ms Lee".into()), text: "I'll talk to her this week.".into() }];
        let mut m = Minutes::default();
        m.add("SAID: \"Ms Lee: I'll talk to her this week.\"", false, &s, 0..1, "");
        assert!(m.finish(templates::by_id(None), None).contains("- \"I'll talk to her this week.\" — Ms Lee [1:02:05]"));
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
        m.add("**Sports carnival** — The carnival moved to Friday because the oval is being resurfaced.", false, &s, 0..3, "");
        let md = m.finish(templates::by_id(None), Some("# Jobs\n- ask Priya\n\n* bus"));
        assert_eq!(
            md,
            format!(
                "## Key points\n- **Sports carnival** — The carnival moved to Friday because the oval is being resurfaced. (please check: Friday) [00:10]\n\n\
## {TASKS_HEADING}\nNone found. Check the transcript if you expected some.\n\n## {NOTES_HEADING}\n- Jobs\n- ask Priya\n- bus"
            )
        );
        assert_eq!(strip_check("It moved to Friday. (please check: Friday) [00:10]"), "It moved to Friday.");
        assert_eq!(strip_stamp("Room [Year 4]"), "Room [Year 4]");
        assert_eq!(strip_stamp("[inaudible: yes]"), "[inaudible: yes]");
        let (open, fixed) = split_for_rewrite(&md);
        assert!(open.starts_with("## Key points") && !open.contains("Possible tasks"));
        assert!(fixed.starts_with("## Possible tasks") && fixed.ends_with("- bus"));
    }

    #[test]
    fn prompt_says_what_kind_of_meeting_it_is() {
        for t in templates::TEMPLATES {
            let p = prompt("hello\n", t, false);
            assert!(p.contains(t.focus) && p.contains("SAID:") && p.ends_with("---\nhello\n---"));
        }
        assert!(prompt("x", templates::by_id(None), true).contains("notes a teacher typed"));
    }
}

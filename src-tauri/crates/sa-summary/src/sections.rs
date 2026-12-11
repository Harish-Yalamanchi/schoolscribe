//! Minutes written from one reading of the whole meeting.
//!
//! The model reads the meeting once (a long one in blocks of `BLOCK_TOKENS`) and then answers a few
//! questions about it in the same conversation, so each answer costs only its own writing:
//! 1. What is this meeting, and what are its topics? Saying it first helps the model make sense of badly heard speech.
//! 2. Which topics matter most, if it listed many? The others are only named, under "Also discussed".
//!    Then, one topic at a time: which lines tell about it, and what do they say? Looking the lines up first
//!    makes the model exact, and code drops the topic if none of them is in the transcript.
//! 3. Decisions, action items and open questions. Each comes with the words that show it. Code looks the
//!    words up in the transcript and drops the item if nobody said them, or if they don't settle
//!    anything or ask for anything.
//! 4. The overview.
//!
//! Earlier versions read the meeting in many short parts and joined the facts. In a real room, where
//! many words are heard wrong, a short part makes no sense on its own and neither did the minutes.
//! Asking the model to check its own answers, or what it had left out, was
//! also tried: it called everything correct, and repeated itself. Asked to put misheard words right, it
//! guessed, so words stay as they were heard and the teacher corrects them. Asked for the most important
//! things in one go, it took them all from one half of the meeting.
//!
//! Numbers, days and names the transcript never mentions are marked "please check". A changed meaning
//! can still get through, which is why the app says the minutes are a draft.

use std::collections::HashSet;
use std::ops::Range;

use crate::prepare::{self, Line};
use crate::templates::Template;

/// Minutes in one go, for meetings that fit in one read.
#[path = "brief.rs"]
pub mod brief;

pub const OVERVIEW_HEADING: &str = "Overview";
pub const DECISIONS_HEADING: &str = "Decisions";
pub const ACTIONS_HEADING: &str = "Action items";
pub const QUESTIONS_HEADING: &str = "Open questions";
/// Topics that matter less, by name only. The app shows them beside the minutes.
pub const ALSO_HEADING: &str = "Also discussed";
pub const NOTES_HEADING: &str = "From your notes";
/// Sections in minutes written by earlier versions that an edit tool must not reword either.
const OLD_FIXED: &[&str] =
    &["Possible tasks and decisions (please confirm)", "Decisions (please confirm)", "Action items (please confirm)", "More detail"];
const NONE: &str = "None recorded.";
const MAX_QUESTIONS: usize = 3;
/// Topics written out from a block of `tokens`, so the minutes of a long meeting stay readable.
pub fn main_topics(tokens: usize, blocks: usize) -> usize {
    match blocks {
        0 | 1 => (tokens / 550).clamp(5, 9),
        2 => 5,
        3 => 3,
        _ => 2,
    }
}
/// Action items of each block. A long meeting has several blocks.
fn max_actions(blocks: usize) -> usize {
    if blocks > 1 { 2 } else { 6 }
}

/// The most the model reads in one go, in tokens: about half an hour of talking.
pub const BLOCK_TOKENS: usize = 6000;
/// Lines repeated at the start of the next block, so a topic isn't cut in half.
const OVERLAP: usize = 3;
pub const CONTEXT_MAX_NEW: usize = 280;
/// One topic: three lines and a summary.
pub const TOPIC_MAX_NEW: usize = 260;
pub const LIST_MAX_NEW: usize = 300;
pub const PICK_MAX_NEW: usize = 130;
pub const OVERVIEW_MAX_NEW: usize = 140;
/// Room for every answer about one block, with `topics` written out.
pub fn answers_max_new(topics: usize) -> usize {
    CONTEXT_MAX_NEW + PICK_MAX_NEW + topics * TOPIC_MAX_NEW + 3 * LIST_MAX_NEW + OVERVIEW_MAX_NEW
}
/// All the questions about one block, read by the model.
pub fn questions_tokens(topics: usize) -> usize {
    1000 + topics * 110
}
/// What the answers about one block usually take (for the estimate and the bar).
pub fn typical_new(topics: usize) -> usize {
    400 + topics * 130
}
/// The overview of a meeting read in several blocks.
pub const JOIN_READ: usize = 700;
pub const JOIN_WRITE: usize = 80;
/// A longer transcript line (an imported file can be one paragraph) is split on sentences.
const MAX_LINE_WORDS: usize = 120;

/// Topics the model lists for itself in each block before it chooses.
fn topics_per_block(blocks: usize) -> usize {
    match blocks {
        0 | 1 => 10,
        2 => 8,
        3 => 6,
        _ => 5,
    }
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
/// The lines as said, with nothing hidden (for minutes written from notes, which may fill in an obvious number).
pub fn text_as_said(lines: &[Source]) -> String {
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

pub fn text_of(lines: &[Source]) -> String {
    let mut out = String::new();
    let mut last: Option<&str> = None;
    for (i, l) in lines.iter().enumerate() {
        if i > 0 && reacts_to_hidden(&lines[i - 1].text, &l.text) {
            continue;
        }
        if let Some(s) = l.speaker.as_deref().filter(|s| last != Some(*s)) {
            out.push_str(s);
            out.push_str(": ");
        }
        last = l.speaker.as_deref();
        out.push_str(&hide_bare_change(&l.text));
        out.push('\n');
    }
    out
}

/// Even blocks of about `max_tokens` at most, so a long meeting doesn't end with a tiny one.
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

/// "It's going up from three hundred to four." never says what of, and the model always made something
/// up (students), whatever it was told. Where that is in the text, word by word: "from" and the end.
fn bare_change(toks: &[&str]) -> Option<(usize, usize)> {
    let num = |i: usize| {
        toks.get(i).and_then(|t| {
            let w = t.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
            number_word(&w).or_else(|| w.replace(',', "").parse().ok())
        })
    };
    let ends = |i: usize| toks.get(i).is_some_and(|t| t.ends_with(['.', '?', '!', ',']));
    (0..toks.len()).filter(|&i| toks[i].eq_ignore_ascii_case("from")).find_map(|i| {
        let mut j = i + 1;
        while num(j).is_some() {
            j += 1;
        }
        if j == i + 1 || !toks.get(j).is_some_and(|t| t.eq_ignore_ascii_case("to")) {
            return None;
        }
        let b = j + 1;
        j = b;
        while num(j).is_some() && !(j > b && ends(j - 1)) {
            j += 1;
        }
        let big = (i + 1..j).filter_map(num).any(|v| v >= 100); // not "from nine to three"
        let unit = toks[i..j].iter().any(|t| t.contains(['$', '%', '£', '€']));
        (j > b && big && !unit && (j == toks.len() || ends(j - 1))).then_some((i, j))
    })
}

/// Words before "from" that belong to the claim: "now it's going up".
const CLAIM_WORDS: usize = 4;

/// The text without such a claim (with only the numbers hidden, the model still guessed), and without the
/// joining words that led up to it. The teacher is asked about it instead (`Minutes::ask_about_numbers`).
fn hide_bare_change(text: &str) -> String {
    const JOINING: &[&str] = &["because", "the", "thing", "so", "and", "but", "that", "then", "um", "uh", "yeah", "is", "that's", "why"];
    let toks: Vec<&str> = text.split_whitespace().collect();
    let Some((i, j)) = bare_change(&toks) else { return text.to_string() };
    let mut head = &toks[..i.saturating_sub(CLAIM_WORDS)];
    while let Some((_, rest)) = head.split_last().filter(|(l, _)| JOINING.contains(&l.to_lowercase().trim_end_matches(','))) {
        head = rest;
    }
    let head = head.join(" ");
    let stop = if head.is_empty() || head.ends_with(['.', '?', '!']) { "" } else { "." };
    format!("{head}{stop} {}", toks[j..].join(" ")).trim().to_string()
}

/// "Wow that's a big jump. Not cheap." after a hidden claim: the model tied it to whatever was
/// left (attendance).
fn reacts_to_hidden(before: &str, text: &str) -> bool {
    const REACTIONS: &[&str] = &["increase", "jump", "cheaper", "cheap", "expensive", "dearer", "decrease", "drop"];
    let toks: Vec<&str> = before.split_whitespace().collect();
    words(text).len() <= 12 && has_phrase(text, REACTIONS) && bare_change(&toks).is_some_and(|(_, end)| end == toks.len())
}

/// The first message: the transcript, and what is this meeting? `block`: which one this is (from 0),
/// and how many there are. `notes_only`: the text is the teacher's notes, not a transcript.
pub fn context_prompt(text: &str, template: &Template, notes_only: bool, block: (usize, usize)) -> String {
    let part = if block.1 > 1 { format!("part {} of {} of ", block.0 + 1, block.1) } else { String::new() };
    let what = if notes_only {
        format!("Below is {part}the notes a teacher typed during a school meeting.")
    } else {
        format!("Below is {part}a school meeting, written down by speech recognition. Some words were heard wrong, and the speakers may not be marked.")
    };
    let focus = if template.focus.is_empty() { String::new() } else { format!(" {}", template.focus) };
    format!(
        "{what}{focus}\n\n---\n{}\n---\n\n\
First, work out what this meeting is. Answer in this layout:\n\
WHO: the jobs of the people meeting, not their names\nABOUT: the exact program, class or event\nWHY: why they are meeting\n\
TOPICS: a numbered list of the main topics, at most {}, a few words each. Cover the meeting from the first minutes to the last, and join topics that belong \
together. Think of {}. School business only, no small talk.",
        text.trim_end(),
        topics_per_block(block.1),
        template.matters
    )
}

/// The topics of the model's first answer: "TOPICS:" and a numbered list.
pub fn listed_topics(raw: &str) -> Vec<String> {
    let list = raw.split("TOPICS").nth(1).unwrap_or("").lines().map(str::trim);
    list.filter(|l| strip_marker(l) != *l).map(tidy_title).filter(|t| !t.is_empty() && !has_phrase(t, PRIVATE)).collect()
}

/// Which `most` of the topics it listed matter most?
pub fn pick_prompt(most: usize) -> String {
    format!(
        "Which {most} topics on your list matter most to staff who weren't there? Take them from the whole meeting, the first half as well as the second. Leave out \
formalities and side remarks first. Copy those {most} lines of your list, and nothing else."
    )
}

/// Topics that are written out only if there is room.
const FORMALITIES: &[&str] = &["apologies", "absence", "minutes acceptance", "acceptance of minutes", "next meeting", "next steps"];

/// The picked topics in their own order, and the others. Topics are found by name, because the model numbers
/// its answer from 1 again. An answer that names too few is filled up from the first topic on.
pub fn pick(topics: Vec<String>, raw: &str, most: usize) -> (Vec<String>, Vec<String>) {
    let mut main: Vec<usize> = Vec::new();
    let named = raw.lines().map(tidy_title).filter_map(|l| topics.iter().position(|t| t.eq_ignore_ascii_case(&l)));
    let formal = |i: &usize| has_phrase(&topics[*i], FORMALITIES);
    let wanted: Vec<usize> = named.chain(0..topics.len()).collect();
    for &i in wanted.iter().filter(|i| !formal(i)).chain(wanted.iter().filter(|i| formal(i))) {
        if main.len() < most && !main.contains(&i) {
            main.push(i);
        }
    }
    let (a, b): (Vec<_>, Vec<_>) = topics.into_iter().enumerate().partition(|(i, _)| main.contains(i));
    (a.into_iter().map(|(_, t)| t).collect(), b.into_iter().map(|(_, t)| t).collect())
}

/// One topic. The rules come with the first one only; the model still sees them after that.
pub fn topic_prompt(topic: &str, first: bool) -> String {
    let rules = if first {
        "- Be exact: give the names, levels, tests, programs, days, amounts and reasons people said. Bad: \"There is a need for more helpers.\" Good: \"The canteen will \
close on Mondays because there are not enough helpers.\"\n\
- Get it the right way round: who asked, who is worried, and who has to do it.\n\
- Use only what was said about this topic. Leave out words that make no sense, and never guess what a number counts.\n\
- An idea that was only suggested stays a suggestion. If an idea was turned down, say so.\n\
- Never give advice of your own. Don't start with \"There is\" or \"There was\".\n\
- Leave out small talk and staff's private lives."
    } else {
        "Same rules. Nothing you have already written."
    };
    format!(
        "Topic: {topic}. First find the 3 lines of the transcript that tell the most about it, from anywhere in the meeting, and copy them. Then say in one or two \
clear sentences, at most 40 words, what people said about it. Layout:\nLINES:\n- ...\n- ...\n- ...\nSUMMARY: ...\n{rules}"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Decision,
    Action,
    Question,
}

pub const LISTS: [Kind; 3] = [Kind::Decision, Kind::Action, Kind::Question];

/// Asks for one list, each item with the words that show it. (Asked for the words first, the model just
/// repeated them as the sentence.)
pub fn list_prompt(kind: Kind, blocks: usize) -> String {
    const SHOW: &str = "Write each one as your own full sentence, then | and the words from the transcript that show it, like this:";
    match kind {
        Kind::Decision => format!(
            "Which things did the group settle in this meeting? Leave out ideas, wishes, problems, and things that were already so before. {SHOW}\n\
- The sports day will be on Monday. | \"okay so let's do it on the Monday then\"\nIf nothing was settled, write NONE."
        ),
        Kind::Action => format!(
            "Which jobs have to be done after this meeting? Go through the whole meeting, also the end, where jobs are often handed out. A job is \
something a person offered to do (\"I can send it round\"), was asked to do (\"can you order them\"), or suggested should happen next \
(\"maybe we could put it on the shared drive\"), and a next meeting that was planned. List at most {}, the most important first. Leave out \
things already done, and a job that staff who weren't there wouldn't understand. Start with a verb and give enough detail to know what to do. Put \
who will do it in brackets, or (?) if the transcript doesn't say the name. Then | and the words from the transcript that show it, like this:\n\
- Order ten more whiteboards (Priya) | \"can you order ten more of them Priya\"\n- Put the timetable on the shared drive (?) | \"maybe we could put the timetable on the shared drive\"\n\
If there are none, write NONE.",
            max_actions(blocks)
        ),
        Kind::Question => format!(
            "Which questions about the school's work are still open: things people said they don't know yet or still have to work out? At most \
{MAX_QUESTIONS}, each ending with a question mark. {SHOW}\n- How will the students get to the pool? | \"I don't know how we'll get there\"\nIf there are none, write NONE."
        ),
    }
}

/// The last question, when the whole meeting was read in one go.
pub const OVERVIEW_PROMPT: &str = "Last, write the overview for the top of the minutes, in two or three plain sentences: who met and about which \
program or event, the main message, and what happens next. No names of people. Reply with the sentences only.";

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

// ---- decisions, actions and questions ---------------------------------------------------------

/// Phrases that contain a cue but settle nothing.
const NOT_A_CUE: &[&str] =
    &["need to know", "have to say", "i'll be honest", "i'm gonna say", "let's see", "we'll see", "we'll figure it out", "we'll decide", "can you imagine", "can you see"];
/// The group settling whatever was just being talked about.
const VOTE_CUES: &[&str] = &["agreed", "we decided", "carried", "seconded", "all in favour", "everyone okay", "everyone happy"];
/// Settles something only if the same line is about it. "Let's" and "we'll" aren't here: one person saying
/// "let's meet regularly" is an idea until the others agree.
const DECISION_CUES: &[&str] = &[
    "decided to", "motion", "i move", "we're going to", "we're not", "we are not", "from now on", "stays as", "keep it", "we keep", "i'd keep", "hold off", "on hold",
    "not yet", "leave it", "cancelled", "same as", "great so", "let's not", "not at this stage",
];
const ACTION_CUES: &[&str] = &[
    "i'll", "i will", "i can", "i'm gonna", "i'm going to", "let me", "we'll", "we will", "can you", "if you can", "as an action", "could you", "would you", "can everyone",
    "could everyone", "can someone", "could someone", "somebody", "someone", "need to", "needs to", "have to", "has to", "please", "make sure", "let's",
    "bring", "push it", "will", "we can", "we could", "maybe we", "would help", "follow up", "should", "going to", "as well",
];
/// Overview sentences that say nothing.
const VAGUE: &[&str] = &["various", "several topics", "no decisions", "no decision"];
/// What an open question sounds like.
const OPEN_CUES: &[&str] = &[
    "don't know", "not sure", "wondering", "question", "work out", "figure out", "yet", "check", "find out", "whether", "maybe", "waiting", "how", "who",
    "when", "where", "which", "no idea", "haven't",
];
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

/// Do people's own words in these lines contain one of these cues?
fn said(lines: &[Source], cues: &[&str]) -> bool {
    lines.iter().any(|l| {
        let mut t = format!(" {} ", words(&l.text).join(" "));
        for n in NOT_A_CUE {
            t = t.replace(&format!(" {n} "), " ");
        }
        has_phrase(&t, cues)
    })
}

/// The lines these words were copied from. The model tidies a quote a little, so most of the words are
/// enough, but they must stand close together.
fn find_quote(quote: &str, lines: &[Source]) -> Option<Range<usize>> {
    let want = words(quote);
    if want.len() < 3 {
        return None;
    }
    let per_line: Vec<Vec<String>> = lines.iter().map(|l| words(&l.text)).collect();
    let mut best: Option<(usize, Range<usize>)> = None;
    for n in 1..=3 {
        for i in 0..(lines.len() + 1).saturating_sub(n) {
            let mut have: Vec<&String> = per_line[i..i + n].iter().flatten().collect();
            let hit = want.iter().filter(|w| have.iter().position(|h| h == w).map(|p| have.swap_remove(p)).is_some()).count();
            // A longer stretch has to explain more than one stray "the".
            if best.as_ref().is_none_or(|(b, r)| hit > *b + usize::from(n > r.len())) {
                best = Some((hit, i..i + n));
            }
        }
    }
    best.filter(|(hit, _)| hit * 5 >= want.len() * 4).map(|(_, r)| r)
}

/// The motion a decision is about, when the model only quoted "Carried.": a line that has most of its words
/// and was voted on right after, and not lost.
fn find_motion(text: &str, lines: &[Source]) -> Option<Range<usize>> {
    let want = content(text);
    (0..lines.len()).map(|i| i..i + 1).find(|at| {
        let after = &lines[at.start..(at.end + 3).min(lines.len())];
        let have = content(&lines[at.start].text);
        want.len() >= 2 && want.intersection(&have).count() * 3 >= want.len() * 2 && said(after, &["carried"]) && !said(after, &["lost", "not carried"])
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

/// "Someone" reads badly in minutes: "Someone suggested a coffee van." → "One person suggested a coffee van."
fn impersonal(text: &str) -> String {
    let t = without_someone(text).unwrap_or_else(|| match SOMEONE.iter().find_map(|s| strip_prefix_ci(text, s).filter(|r| r.starts_with(' '))) {
        Some(rest) => format!("One person{rest}"),
        None => text.to_string(),
    });
    let t = t.replace("If someone", "If anyone").replace("if someone", "if anyone");
    t.replace("someone else", "another person").replace("someone", "a person").replace("somebody", "a person").replace("Someone", "A person").replace("Somebody", "A person")
}

fn days(text: &str) -> HashSet<String> {
    words(text).into_iter().map(|w| w.trim_end_matches('s').to_string()).filter(|w| DAYS_AND_MONTHS.contains(&w.as_str())).collect()
}

/// Two facts that say the same thing: nearly all words shared (in a short one all of them: "the hall is
/// free" isn't "the gym is free"), and no number, day or "not" of the first
/// that the second lacks. (`a` can then be dropped.)
fn covered_by(a: &str, b: &str) -> bool {
    let (ca, cb) = (content(a), content(b));
    ca.len() >= 2
        && ca.difference(&cb).count() * 5 <= ca.len()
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
const AGREEMENT: &[&str] = &["agreed", "decided", "approved", "consensus", "unanimous"];
/// Capitalised words the model adds by itself that aren't anyone's name.
const NOT_NAMES: &[&str] = &["i", "english", "french", "italian", "german", "spanish", "japanese", "chinese", "indonesian", "auslan", "australian", "year", "grade", "term", "week", "pe", "mum", "dad"];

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
    text: String,
    who: String,
    check: Vec<String>,
}

struct Topic {
    title: String,
    text: String,
    check: Vec<String>,
}

/// Collects the model's answers, checks them and writes the Markdown.
#[derive(Default)]
pub struct Minutes {
    topics: Vec<Topic>,
    /// Names of the smaller topics.
    also: Vec<String>,
    items: Vec<Item>,
    overview: String,
    /// Key dates (only in minutes written in one go), with what to check.
    dates: Vec<(String, Vec<String>)>,
}

fn bullet(text: &str, check: &[String]) -> String {
    let check = if check.is_empty() { String::new() } else { format!("{CHECK_OPEN}{})", check.join(", ")) };
    format!("- {text}{check}")
}

/// Wordy starts, and what to write instead.
const LEAD_INS: &[(&str, &str)] = &[
    ("There is a need to ", "The team needs to "),
    ("There is a need for ", "The team needs "),
    ("There was a suggestion to ", "It was suggested to "),
    ("There is a suggestion to ", "It was suggested to "),
    ("There is a concern that ", "One concern is that "),
    ("There are concerns that ", "One concern is that "),
];
/// "The team needs to …" is a wish until it is settled.
const WISHES: &[&str] = &["The team needs", "The team should", "The group needs", "Teachers need", "Staff need", "There needs", "One concern", "The plan is to"];
/// Somebody's own job hunt, told before the meeting got going. The model was told to leave it out.
const PRIVATE: &[&str] = &["applied for a job", "applied for jobs", "applying for jobs", "applying for a job", "job application", "job applications"];
/// A bullet that starts like this only says that something was talked about.
const EMPTY_STARTS: &[&str] = &[
    "There is a discussion", "There was a discussion", "There is discussion", "There was discussion", "Discussion ", "The meeting covered", "The team discussed",
    "The group discussed",
];

fn plain_start(text: &str) -> String {
    LEAD_INS.iter().find_map(|(a, b)| strip_prefix_ci(text, a).map(|r| format!("{b}{r}"))).unwrap_or_else(|| text.to_string())
}

/// "### 1. Student progress/Highlights" → "Student progress and highlights"
fn tidy_title(line: &str) -> String {
    let t = line.trim_matches(['#', '*', ' ', ':', '.']);
    let t = strip_marker(strip_prefix_ci(t, "Topic:").unwrap_or(t)).trim_matches(['*', ' ', ':']);
    let mut parts: Vec<String> = t.split('/').map(|p| p.trim().to_string()).collect();
    if parts.len() < 2 || parts.iter().any(|p| p.len() < 2) {
        return t.to_string(); // "Year 5/6"
    }
    for p in parts.iter_mut().skip(1) {
        // "PE" keeps its capitals.
        if !p.chars().take(2).all(char::is_uppercase) {
            let mut c = p.chars();
            *p = c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default();
        }
    }
    let last = parts.pop().unwrap_or_default();
    format!("{} and {last}", parts.join(", "))
}

impl Minutes {
    /// One topic: the lines it came from, and what they say. It is only named if none of the lines is in
    /// the transcript, or if the model ran out of room (`cut`). `known`: see `to_check`.
    pub fn add_topic(&mut self, title: String, raw: &str, cut: bool, lines: &[Source], known: &str) {
        let raw = raw.replace("**", "");
        let (shown, text) = raw.split_once("SUMMARY").unwrap_or(("", ""));
        let text = text.trim_start_matches([':', ' ', '\n']).lines().next().unwrap_or("");
        let found = shown.lines().map(str::trim).filter(|l| strip_marker(l) != *l).any(|l| find_quote(strip_marker(l), lines).is_some());
        let text = tidy_sentence(&drop_invented_currency(text, lines));
        let empty = says_nothing(&text) || has_phrase(&text, PRIVATE) || EMPTY_STARTS.iter().any(|e| strip_prefix_ci(&text, e).is_some());
        if cut || !found || empty {
            return self.name(title, lines, known);
        }
        let text = impersonal(&plain_start(&text));
        if !self.topics.iter().any(|t| covered_by(&text, &t.text)) {
            let check = to_check(&text, lines, known);
            // "Finance (budget, carpet)": the sentence has the details.
            let title = title.split_once(" (").map_or(title.as_str(), |(t, _)| t).to_string();
            self.topics.push(Topic { title, text, check });
        }
    }

    /// Names a smaller topic, unless most of its words are in one the minutes already have.
    pub fn name(&mut self, topic: String, lines: &[Source], known: &str) {
        let c = content(&topic);
        let told = |text: &str| c.intersection(&content(text)).count() * 3 >= c.len() * 2;
        if !c.is_empty() && to_check(&topic, lines, known).is_empty() && !self.topics.iter().any(|t| told(&format!("{} {}", t.title, t.text))) && !self.also.iter().any(|a| told(a)) {
            self.also.push(topic);
        }
    }

    /// The model's decisions, actions or questions of one block: sentence | "words said".
    pub fn add_list(&mut self, kind: Kind, raw: &str, cut: bool, lines: &[Source], known: &str, blocks: usize) {
        let before = self.items.len();
        let mut rows: Vec<&str> = raw.lines().map(strip_marker).filter(|l| l.contains('|')).collect();
        if cut {
            rows.pop();
        }
        for l in rows {
            let Some((text, shown)) = l.split_once('|') else { continue };
            let (text, named) = split_owner(text);
            let text = impersonal(&plain_start(&tidy_sentence(&drop_invented_currency(text, lines))));
            let near = |at: &Range<usize>, before: usize, after: usize| &lines[at.start.saturating_sub(before)..(at.end + after).min(lines.len())];
            let proves = |at: &Range<usize>| match kind {
                Kind::Decision => said(near(at, 0, 3), VOTE_CUES) || said(near(at, 0, 0), DECISION_CUES),
                Kind::Action => said(near(at, 1, 1), ACTION_CUES),
                Kind::Question => near(at, 0, 0).iter().any(|l| l.text.contains('?')) || said(near(at, 0, 0), OPEN_CUES),
            };
            // One pair of quotes, or several joined with "and".
            let shown = shown.replace(['“', '”'], "\"");
            let quoted = shown.split('"').filter_map(|q| find_quote(q, lines)).find(proves);
            let Some(at) = quoted.or_else(|| (kind == Kind::Decision).then(|| find_motion(&text, lines)).flatten()) else { continue };
            let full = match kind {
                Kind::Question => self.items.iter().filter(|i| i.kind == kind).count() >= MAX_QUESTIONS,
                Kind::Action => self.items.len() - before >= max_actions(blocks),
                Kind::Decision => false,
            };
            // "Determine the exact structure." isn't a question, and "you move on, you need to prepare" is the chair
            // letting people go.
            let off = (kind == Kind::Question && !text.ends_with('?')) || (kind == Kind::Action && said(near(&at, 0, 0), &["move on"]));
            // Still somebody talking: "Prepare your space".
            let copied = has_phrase(&text, &["i", "i'll", "i'm", "let's", "we'll", "your"]);
            let wish = kind == Kind::Decision && (hedged(&text) || has_phrase(&text, &["should", "to decide"]) || WISHES.iter().any(|w| text.starts_with(w)));
            if full || off || copied || wish || says_nothing(&text) || self.items.iter().any(|i| (i.kind == kind || kind == Kind::Question) && covered_by(&text, &i.text)) {
                continue;
            }
            let mut check = to_check(&text, lines, known);
            check.retain(|c| !c.starts_with('“')); // "agreed": checked above
            let who = if kind == Kind::Action { owner(named, &text, near(&at, 0, 0), near(&at, 2, 2), known) } else { String::new() };
            let text = if who.is_empty() { text } else { text.trim_end_matches('.').to_string() };
            self.items.push(Item { kind, text, who, check });
        }
    }

    /// "I move that …" and then "Carried" is always a decision, also when the model left it out. It is given in the
    /// words of the person who moved it.
    pub fn add_carried_motions(&mut self, lines: &[Source]) {
        for (i, l) in lines.iter().enumerate() {
            let lower = l.text.to_ascii_lowercase();
            let Some(at) = lower.find("i move that ") else { continue };
            let moved = sentences(&l.text[at + "i move that ".len()..]).first().map_or("", |s| s.trim_end_matches(['.', ',', '?', '!'])).to_string();
            let after = &lines[i..(i + 4).min(lines.len())];
            let want = content(&moved);
            let listed = self.items.iter().any(|x| x.kind == Kind::Decision && want.intersection(&content(&x.text)).count() * 2 >= want.len());
            if want.len() >= 2 && !listed && said(after, &["carried"]) && !said(after, &["lost", "not carried"]) {
                self.items.push(Item { kind: Kind::Decision, text: format!("Motion carried: \"{moved}\"."), who: String::new(), check: Vec::new() });
            }
        }
    }

    /// Asks the teacher about the numbers that were hidden from the model.
    pub fn ask_about_numbers(&mut self, lines: &[Source]) {
        for l in lines {
            let toks: Vec<&str> = l.text.split_whitespace().collect();
            if let Some((i, j)) = bare_change(&toks) {
                let said = toks[i.saturating_sub(CLAIM_WORDS)..j].join(" ");
                let text = format!("What is this number? \"{}\"", said.trim_end_matches(['.', ',', '?', '!']));
                self.items.push(Item { kind: Kind::Question, text, who: String::new(), check: Vec::new() });
            }
        }
    }

    /// For a meeting read in several blocks: the overview is written from the finished key points.
    pub fn overview_prompt(&self) -> Option<String> {
        let list: Vec<String> = self.topics.iter().map(|t| format!("- {}: {}", t.title, t.text)).collect();
        (!list.is_empty())
            .then(|| format!("These are the key points of a school meeting.\n\n{}\n\n{}", list.join("\n"), OVERVIEW_PROMPT.replacen("Last, write", "Write", 1)))
    }

    /// Keeps the sentences of the model's overview that add no number, day or name of their own.
    pub fn set_overview(&mut self, raw: &str, lines: &[Source], known: &str) {
        let text = raw.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#') && !l.ends_with(':')).collect::<Vec<_>>().join(" ");
        let fine = |s: &&str| words(s).len() >= 4 && !has_phrase(s, VAGUE) && to_check(s, lines, known).is_empty();
        self.overview = sentences(&text.replace("**", "")).into_iter().filter(fine).take(3).map(impersonal).collect::<Vec<_>>().join(" ");
    }

    /// `notes`: the teacher's own notes, shown as typed.
    pub fn finish(self, template: &Template, notes: Option<&str>) -> String {
        let list = |k: Kind| {
            let l: Vec<String> = self.items.iter().filter(|i| i.kind == k).map(|i| bullet(&format!("{}{}", i.text, i.who), &i.check)).collect();
            if l.is_empty() { NONE.to_string() } else { l.join("\n") }
        };
        // One bullet for each topic: a heading for each made short minutes look long.
        let row = |t: &Topic| if t.title.is_empty() { bullet(&t.text, &t.check) } else { bullet(&format!("**{}:** {}", t.title, t.text), &t.check) };
        let topics: Vec<String> = self.topics.iter().map(row).collect();
        let points = if topics.is_empty() { NONE.to_string() } else { topics.join("\n") };
        let mut out = if self.overview.is_empty() { String::new() } else { format!("## {OVERVIEW_HEADING}\n{}\n\n", self.overview) };
        let dates = if self.dates.is_empty() {
            String::new()
        } else {
            format!("## {}\n{}\n\n", brief::DATES_HEADING, self.dates.iter().map(|(d, c)| bullet(d, c)).collect::<Vec<_>>().join("\n"))
        };
        out.push_str(&format!(
            "## {}\n{points}\n\n{dates}## {DECISIONS_HEADING}\n{}\n\n## {ACTIONS_HEADING}\n{}",
            template.heading,
            list(Kind::Decision),
            list(Kind::Action),
        ));
        if self.items.iter().any(|i| i.kind == Kind::Question) {
            out.push_str(&format!("\n\n## {QUESTIONS_HEADING}\n{}", list(Kind::Question)));
        }
        if !self.also.is_empty() {
            out.push_str(&format!("\n\n## {ALSO_HEADING}\n{}", self.also.iter().map(|t| format!("- {t}")).collect::<Vec<_>>().join("\n")));
        }
        if let Some(n) = notes.map(tidy_notes).filter(|n| !n.is_empty()) {
            out.push_str(&format!("\n\n## {NOTES_HEADING}\n"));
            out.push_str(&n.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n"));
        }
        out
    }
}

/// "Order whiteboards (Priya)" → the job, and who.
fn split_owner(text: &str) -> (&str, &str) {
    let t = text.trim().trim_end_matches('.');
    match t.strip_suffix([')', ']']).and_then(|r| r.rfind(['(', '[']).map(|i| (r[..i].trim(), r[i + 1..].trim()))) {
        Some((job, who)) if who != "please check" => (job, who),
        _ => (text.trim(), ""),
    }
}

/// Who does a job: the speaker who offered, or a name the model gave if it was said nearby.
/// "" when the job itself says who.
fn owner(named: &str, text: &str, quoted: &[Source], near: &[Source], known: &str) -> String {
    const OFFERS: &[&str] = &["i'll", "i will", "i can", "i'm gonna", "i'm going to", "let me"];
    let offer = quoted.iter().find(|l| has_phrase(&l.text, OFFERS)).and_then(|l| l.speaker.as_deref());
    // "Others" is everyone on the far side of a call, and "You" everyone in the room with the laptop.
    if let Some(s) = offer.filter(|s| *s != "Others" && *s != "You") {
        return format!(" — {s}");
    }
    let heard = near.iter().map(|l| l.text.as_str()).chain([known]).collect::<Vec<_>>().join(" . ");
    let name = words(named).join(" ");
    // A name, not words somebody said: "(I'm gonna share it)" is no owner.
    let spoken = named.contains(['\'', '’']) || words(named).len() > 3 || words(named).first().is_some_and(|w| w == "i");
    let real = !spoken
        && named.chars().next().is_some_and(char::is_uppercase)
        && !["Others", "You", "Speaker", "The ", "A ", "Some", "Every", "Any", "Staff", "Teacher"].iter().any(|x| named == *x || (x.len() > 1 && named.starts_with(x)));
    if real && has_phrase(&heard, &[&name]) {
        return if has_phrase(text, &[&name]) { String::new() } else { format!(" — {named}") };
    }
    " — owner not confirmed".to_string()
}

/// Minutes split for an edit tool: what comes before the sections it may reword, those sections, and
/// the rest. Decisions, action items, everything after them and the teacher's own notes are never reworded.
pub fn split_for_rewrite(markdown: &str) -> (String, String, String) {
    let (mut before, mut open, mut after) = (Vec::new(), Vec::new(), Vec::new());
    let mut keep = false;
    for l in markdown.lines() {
        if let Some(h) = l.trim().strip_prefix("## ").map(str::trim) {
            // Minutes in another language have their headings in that language.
            let h = crate::languages::english_heading(h);
            keep = [brief::DATES_HEADING, DECISIONS_HEADING, ACTIONS_HEADING, QUESTIONS_HEADING, ALSO_HEADING, NOTES_HEADING].contains(&h) || OLD_FIXED.contains(&h);
        }
        if !open.is_empty() && (keep || !after.is_empty()) {
            after.push(l);
        } else if keep {
            before.push(l);
        } else {
            open.push(l);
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
    fn nobody_is_called_someone() {
        for (a, b) in [
            ("Someone suggested getting a coffee van.", "One person suggested getting a coffee van."),
            ("Someone needs to ring the office.", "Ring the office."),
            ("If someone swaps a duty, it goes on the sheet.", "If anyone swaps a duty, it goes on the sheet."),
            ("The office needs somebody to check the cards.", "The office needs a person to check the cards."),
            ("Dana will help.", "Dana will help."),
        ] {
            assert_eq!(impersonal(a), b);
        }
    }

    #[test]
    fn a_number_nobody_explained_goes_to_the_teacher() {
        assert_eq!(hide_bare_change("It matters because the thing so now it's going up from three hundred to four. Big."), "It matters. Big.");
        for same in ["It goes from 300 to 400 students.", "Open from nine to three.", "The fee goes from $300 to $400.", "From Monday to Friday", "from three hundred to"] {
            assert_eq!(hide_bare_change(same), same);
        }
        let said = src(&["It goes from three hundred to four.", "Wow that's a big jump. Not cheap.", "It's a big increase in lates."]);
        assert_eq!(text_of(&said).trim(), "It's a big increase in lates.");
        let mut m = Minutes::default();
        m.ask_about_numbers(&src(&["so now it's going up from three hundred to four. Big.", "It's on Monday."]));
        assert!(m.finish(templates::by_id(None), None).ends_with("- What is this number? \"now it's going up from three hundred to four\""));
    }

    #[test]
    fn quotes_must_be_in_the_transcript() {
        let s = src(&["we talked about the bus", "um let's meet at a regular time", "on the timetable", "okay"]);
        assert_eq!(find_quote("let's meet at a regular time on the timetable", &s), Some(1..3));
        assert_eq!(find_quote("Let's meet at the regular time", &s), Some(1..2));
        assert_eq!(find_quote("I don't know how we'll get there", &s), None);
        assert_eq!(find_quote("the bus", &s), None, "too short to prove anything");
        assert_eq!(find_quote("we talked about the bus", &[]), None);
    }

    #[test]
    fn lists_keep_only_what_was_said() {
        let mut s = src(&[
            "okay let's hold the fete on the Saturday",
            "agreed",
            "the price is going up to fifty",
            "that's a lot",
            "it is what it is",
            "I'll ring the bus company tomorrow",
            "thanks",
            "nice weather today",
            "that's good",
            "can you print the forms Dana",
            "sure",
            "right then",
            "I don't know which hall yet",
            "I say let's meet every week",
            "yeah",
            "you move on, you need to prepare the room",
        ]);
        s[5].speaker = Some("Ms Lee".into());
        let mut m = Minutes::default();
        let decisions = "Here they are:\n- The fete will be on Saturday. | \"good day\" and \"okay let's hold the fete on the Saturday\"\n\
- The price will be 50. | \"the price is going up to fifty\"\n- The sports day will be on Monday. | \"okay so let's do it on the Monday then\"\n\
- There is a need for a fete. | \"okay let's hold the fete on the Saturday\"\n- The group will meet every week. | \"I say let's meet every week\"";
        m.add_list(Kind::Decision, decisions, false, &s, "", 1);
        let actions = "- Ring the bus company tomorrow (?) | \"I'll ring the bus company tomorrow\"\n- Print the forms (Dana) | “can you print the forms Dana”\n\
- Print the forms [Priya] | \"can you print the forms\"\n- Pay a lot of money (?) | \"that's a lot\"\n- Prepare the room for next year (?) | \"you need to prepare the room\"";
        m.add_list(Kind::Action, actions, false, &s, "", 1);
        m.add_list(Kind::Question, "- Work out the hall. | \"I don't know which hall yet\"\n- Which hall will it be in? | \"I don't know which hall yet\"\n- x | \"y", true, &s, "", 1);
        let md = m.finish(templates::by_id(None), None);
        assert!(md.contains("## Decisions\n- The fete will be on Saturday.\n\n"), "{md}");
        assert!(md.contains("## Action items\n- Ring the bus company tomorrow — Ms Lee\n- Print the forms — Dana\n\n"), "{md}");
        assert!(md.ends_with("## Open questions\n- Which hall will it be in?"), "{md}");
        // Words somebody said in the owner's place are no name.
        let said = src(&["I'm gonna share it", "Dana can share the document"]);
        assert!(!owner("I'm gonna share it", "Share the document.", &said[..1], &said, "").contains("gonna"));
        assert_eq!(owner("Dana", "Share the document.", &said[1..], &said, ""), " — Dana");
    }

    #[test]
    fn a_carried_motion_is_found_without_its_words() {
        let s = src(&[
            "I move that long pants are an option for all students",
            "second",
            "all in favour, carried",
            "motion to hire the hall to the dance school",
            "all in favour, two, against, five",
            "the motion is lost",
            "some parents want a later start",
            "thanks",
        ]);
        let mut m = Minutes::default();
        let raw = "- Long pants are an option for all students. | \"Carried.\"\n- The hall will be hired to the dance school. | \"Carried.\"\n\
- School will have a later start for parents. | \"Carried.\"";
        m.add_list(Kind::Decision, raw, false, &s, "", 1);
        let md = m.finish(templates::by_id(None), None);
        assert!(md.contains("## Decisions\n- Long pants are an option for all students.\n\n"), "{md}");

        let mut m = Minutes::default();
        m.add_carried_motions(&s);
        m.add_carried_motions(&s);
        let md = m.finish(templates::by_id(None), None);
        assert!(md.contains("## Decisions\n- Motion carried: \"long pants are an option for all students\".\n\n"), "{md}");
    }

    #[test]
    fn a_job_can_follow_from_a_decision() {
        let s = src(&["so we'll hold off on the shade sail until we have a second quote", "I'll chase up a second quote for the shade sail"]);
        let mut m = Minutes::default();
        m.add_list(Kind::Decision, "- The shade sail will be held off until a second quote is obtained. | \"we'll hold off on the shade sail\"", false, &s, "", 1);
        m.add_list(Kind::Action, "- Chase up a second quote for the shade sail (?) | \"I'll chase up a second quote\"", false, &s, "", 1);
        let md = m.finish(templates::by_id(None), None);
        assert!(md.contains("- The shade sail will be held off") && md.contains("- Chase up a second quote for the shade sail — owner"), "{md}");
    }

    #[test]
    fn minutes_follow_the_layout() {
        let s = src(&["Hello all", "The sports carnival moved to Thursday the twelfth", "because the oval is being resurfaced"]);
        let mut m = Minutes::default();
        for t in listed_topics("WHO: staff\n**TOPICS:**\n1. Hello to all\n2. Carnival oval\n3. Job applications\n4. Desk for Priya\n") {
            m.name(t, &s, "");
        }
        let shown = "LINES:\n- The sports carnival moved to Thursday\n- something else entirely here\n";
        for (title, raw, cut) in [
            ("Sports carnival", format!("{shown}\n**SUMMARY:** The carnival moved to Friday because the oval is being resurfaced."), false),
            ("Oval (grass, paint)", format!("{shown}SUMMARY: There is a need to resurface the oval."), false),
            ("Again", format!("{shown}SUMMARY: The carnival moved to Friday."), false),
            ("Hall", format!("{shown}SUMMARY: There was a discussion about the hall."), false),
            ("Garden", "LINES:\n- we will dig up the whole garden\nSUMMARY: The garden will be dug up.".to_string(), false),
            ("Choir", format!("{shown}SUMMARY: The choir sings on"), true),
        ] {
            m.add_topic(title.to_string(), &raw, cut, &s, "");
        }
        m.set_overview("The meeting was about the sports carnival. It cost 900 dollars. Various things were discussed.", &s, "");
        let md = m.finish(templates::by_id(None), Some("# Jobs\n- ask Priya\n\n* bus"));
        assert_eq!(
            md,
            "## Overview\nThe meeting was about the sports carnival.\n\n\
## Key points\n- **Sports carnival:** The carnival moved to Friday because the oval is being resurfaced. (please check: Friday)\n\
- **Oval:** The team needs to resurface the oval.\n\n\
## Decisions\nNone recorded.\n\n## Action items\nNone recorded.\n\n## Also discussed\n- Hello to all\n- Carnival oval\n- Hall\n- Garden\n- Choir\n\n\
## From your notes\n- Jobs\n- ask Priya\n- bus"
        );
        assert_eq!(strip_check("It moved to Friday. (please check: Friday) [00:10]"), "It moved to Friday.");
        assert_eq!(strip_stamp("Room [Year 4]"), "Room [Year 4]");
        assert_eq!(strip_stamp("[inaudible: yes]"), "[inaudible: yes]");
        let (before, open, after) = split_for_rewrite(&md);
        assert!(before.is_empty() && open.starts_with("## Overview") && open.ends_with("resurface the oval."));
        assert!(after.starts_with("## Decisions") && after.ends_with("- bus"));
        for old in OLD_FIXED {
            let (before, open, after) = split_for_rewrite(&format!("## Key points\n- Bus\n\n## {old}\n- Do it"));
            assert!(before.is_empty() && open == "## Key points\n- Bus" && after.ends_with("Do it"));
            let (before, open, _) = split_for_rewrite(&format!("## {old}\n- Do it\n\n## Key points\n- Bus"));
            assert!(before.ends_with("Do it") && open == "## Key points\n- Bus");
        }
    }

    #[test]
    fn the_topics_that_matter_are_picked() {
        let all = || ["Bus", "Hall", "Fete", "Camp"].map(String::from).to_vec();
        assert_eq!(pick(all(), "Here:
1. Camp
2. **Hall**
3. Hall
4. Pool", 3), (vec!["Bus".into(), "Hall".into(), "Camp".into()], vec!["Fete".into()]));
        let council = ["Apologies", "Finance", "Fete"].map(String::from).to_vec();
        assert_eq!(pick(council, "1. Apologies\n2. Finance", 2).1, vec!["Apologies".to_string()]);
        assert_eq!(pick(all(), "", 9).1, Vec::<String>::new());
        assert_eq!((main_topics(700, 1), main_topics(5200, 1), main_topics(5200, 3)), (5, 9, 3));
    }

    #[test]
    fn titles_are_tidied() {
        for (a, b) in [
            ("### 1. Student progress/Highlights", "Student progress and highlights"),
            ("**Topic: Camp**", "Camp"),
            ("2. Next meeting date.", "Next meeting date"),
            ("## Sport/PE:", "Sport and PE"),
            ("### Budget/Facilities/Uniforms", "Budget, facilities and uniforms"),
            ("### Year 5/6", "Year 5/6"),
            ("###", ""),
        ] {
            assert_eq!(tidy_title(a), b);
        }
    }

    #[test]
    fn prompts_fit_the_kind_of_meeting() {
        for t in templates::TEMPLATES {
            let p = context_prompt("hello\n", t, false, (0, 1));
            assert!(p.contains(t.focus) && p.contains("---\nhello\n---\n"));
            assert!(p.contains(t.matters));
        }
        let staff = templates::by_id(None);
        assert!(context_prompt("x", staff, true, (1, 3)).contains("part 2 of 3 of the notes a teacher typed"));
        assert!(context_prompt("x", staff, false, (0, 1)).contains("at most 10,") && context_prompt("x", staff, false, (0, 9)).contains("at most 5,"));
    }
}

//! Minutes in one go, for a meeting that fits in one read: one prompt writes the whole summary in the shape
//! teachers asked for, one short follow-up question finds the jobs again with the words that show them, and
//! code tidies the result (repeats, "you", dates that aren't dates, jobs nobody spoke of).
//! Longer meetings still use the topic-by-topic method in `sections`.

use super::*;

/// Transcript tokens that still fit in one read (about an hour of talk).
pub const MAX_TOKENS: usize = 10_000;
/// The prompt around the transcript, and the action question after it.
pub const PROMPT_TOKENS: usize = 1_000;
pub const MAX_NEW: usize = 1_500;
/// What the summary usually takes to write, for the time estimate.
pub const TYPICAL_NEW: usize = 1_000;
pub const ACTIONS_MAX_NEW: usize = 450;
const MAX_POINTS: usize = 10;
const MAX_DATES: usize = 8;
const MAX_ACTIONS: usize = 8;
const MAX_OPEN: usize = 4;
pub const DATES_HEADING: &str = "Key dates";

/// A part of the meeting the model takes notes on (about ten minutes of talk).
pub const PART_TOKENS: usize = 1_800;
/// The longest notes on one part.
pub const NOTES_MAX_NEW: usize = 420;
/// What notes on one part usually take.
pub const NOTES_TYPICAL: usize = 260;

/// The transcript with a "=== Part 2 of 3 ===" line before each part.
pub fn with_parts(lines: &[Source], parts: &[Range<usize>]) -> String {
    let n = parts.len();
    parts.iter().enumerate().map(|(i, r)| format!("=== Part {} of {n} ===\n{}", i + 1, text_as_said(&lines[r.clone()]))).collect::<Vec<_>>().join("\n")
}

const NOTE_RULES: &str = "One line per point, starting with \"- \", in the order it was said, at most 12 lines.
- Keep people's names, levels, programs, numbers and dates as said. When a number or word was clearly cut short or misheard but the \
context makes its meaning obvious, write the meaning and add (please check), like \"the fee goes from 500 to 700 (please check)\".
- Say who raised, asked for or offered something when a name or role is said.
- Note what people do in class (routines, activities, exams), worries, reasons, rules, requests, offers (\"I can…\"), suggestions \
(\"maybe we could…\"), and people leaving or not coming.
- Write each note in your own plain words. Skip small talk and lines that make no sense.";

/// The first question: the transcript, and notes on its first part.
pub fn notes_first(text: &str, tpl: &Template, parts: usize) -> String {
    let called = tpl.called;
    format!(
        "Below is {called}, written down by speech recognition. Some words were heard wrong, and the speakers may not be marked. It is in \
{parts} part{}.\n---\n{text}\n---\nFirst, take notes on Part 1 only. {NOTE_RULES}",
        if parts == 1 { "" } else { "s" }
    )
}

/// Notes on part `part` (counted from 1).
pub fn notes_next(part: usize) -> String {
    format!("Now take notes on Part {part} only, the same way. Nothing you already noted.")
}

/// The whole summary in the shape teachers asked for. `input`: the transcript or notes it reads, or None when it
/// writes from the notes it has just taken.
pub fn prompt(tpl: &Template, input: Option<(&str, bool)>, parts: usize) -> String {
    let called = tpl.called;
    let heading = tpl.heading;
    let covers = tpl.covers;
    let source = match input {
        None => "Write them from your notes above, which cover the whole meeting in order. Check them against the transcript.".to_string(),
        Some((_, true)) => "The input is the teacher's own typed notes, so it may be short and in note form.".to_string(),
        Some((_, false)) => "The input comes from speech-to-text, so it may contain errors, filler and broken sentences.".to_string(),
    };
    let what = if input.is_none() { "the meeting" } else { "the input" };
    let cover = if input.is_none() && parts > 1 {
        format!("Go through your notes part by part, in order: give each of the {parts} parts about {} bullets. Small points can share a bullet.", (10 / parts).max(2))
    } else {
        "Cover the meeting from start to end. Every topic discussed gets a bullet; small topics can share one.".to_string()
    };
    let mut out = format!(
        "Now write the minutes of {called}.
{source}
Use ONLY what is in {what}. Never add, guess or invent anything.

Understand the context. When a word or number was clearly cut short or misheard but the meeting makes its meaning obvious, write the \
meaning and add (please check). Example: \"the fee goes from five hundred to seven\" → \"The fee goes up from 500 to 700 (please check).\" \
When something makes no sense even in context, leave it out.

These meetings usually cover: {covers}. Use these to group points, but only include topics actually discussed.

Write exactly this format:

## {OVERVIEW_HEADING}
2 sentences: what the meeting covered and the main outcome.

## {heading}
Max 10 bullets, each starting with \"- \", then a bold label of 2-4 words, then two sentences in your own words that keep the details from the notes: names of people, levels (like A1 or B1), exams, programs, numbers and reasons.
- {cover}
- One topic, one bullet: a fact in one bullet never appears in another.
- Keep every note about people leaving or not coming, rules and requirements (legal, policy), workload and time, and what teachers do in class.
- Say who raised or asked for something only when a name or role (leadership, a teacher, a parent) is said.
- Include concerns people want raised with leadership.

## {DATES_HEADING}
Every event, deadline or schedule change mentioned, one per line starting with \"- \", exactly as said. If none, leave this section out.

## {DECISIONS_HEADING}
Only things the group clearly agreed (\"agreed\", \"decided\", \"we'll do\", a motion carried). A suggestion from one person is not a decision. \
A motion that was lost goes here too, saying it was lost. If none, write \"{NONE}\"

## {ACTIONS_HEADING}
Max 8, each starting with \"- \". Format: task — owner (or \"owner not confirmed\").
Include tasks people agreed to, next steps from leadership, emails to send, questions to take to someone, access to give, and meetings to schedule.

## {QUESTIONS_HEADING}
Max 4, each starting with \"- \". Only things people said they don't know yet or still have to find out. Not explanations, and not chatter \
at the end of the meeting.

Rules:
- Say everything once.
- Numbers: write them as digits. Add a unit ($, %, students, minutes) only if the speaker says it or the context makes it obvious, then add (please check). Never guess what a number refers to.
- Dates and times: copy exactly (e.g. \"2:45\", \"Wednesday the 16th\", \"week 11\").
- If a speaker corrects themselves, use the corrected version.
- Skip small talk, jokes, gossip and personal chat.
- Never write \"someone\" or \"you\" as an owner or in a question. Never write placeholders like [name].
- No timestamps."
    );
    if let Some((text, _)) = input {
        out = out.replacen("Now write the minutes", "You are writing minutes", 1);
        out.push_str(&format!("\n\nInput:\n{text}"));
    }
    out
}

/// Asked after the summary, in the same conversation: the jobs again, each with the words that show it, so
/// code can check them against the transcript.
pub fn actions_prompt() -> String {
    format!(
        "Now go through the meeting once more, from the first minute to the last, only for jobs. A job is something a person offered to \
do (\"I can send it round\", \"we'll try that at home\"), was asked to do (\"can you order them\"), or suggested should happen next (\"maybe we could put it on the \
shared drive\"): emails to send, things to check or ask about, resources to share, access to give. Leave out things already done. List at most \
{MAX_ACTIONS}. Start with a verb. Put who will do it in brackets, or (?) if no name is said. Then | and the words from the transcript that show \
it, like this:\n- Order ten more whiteboards (Priya) | \"can you order ten more of them Priya\"\n- Put the timetable on the shared drive (?) | \
\"maybe we could put the timetable on the shared drive\"\nIf there are none, write NONE."
    )
}

/// Asked last: the decisions once more, each with the words that show it.
pub fn decisions_prompt() -> String {
    "Last, the decisions once more. Which things did the group settle: what was agreed or decided, a plan the others accepted, an idea the \
group turned down, a motion carried or lost? A suggestion nobody took up is not a decision. Write each as your own full sentence, then | and \
the words from the transcript that show it, like this:\n- Tom will do a check-in every Monday. | \"great, so Tom does the check-in\"\n- Starting \
later on Mondays was turned down. | \"let's not do that\"\nIf there are none, write NONE."
        .to_string()
}

pub const DECISIONS_MAX_NEW: usize = 300;

/// "## Key points" → which part of the summary follows.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Overview,
    Points,
    Dates,
    Decisions,
    Actions,
    Questions,
    Other,
}

fn part_of(heading: &str, tpl: &Template) -> Part {
    let h = heading.trim_matches(['#', '*', ' ', ':']).to_lowercase();
    let is = |name: &str| h == name.to_lowercase();
    if is(OVERVIEW_HEADING) {
        Part::Overview
    } else if is(tpl.heading) || h == "key points" {
        Part::Points
    } else if is(DATES_HEADING) {
        Part::Dates
    } else if is(DECISIONS_HEADING) {
        Part::Decisions
    } else if is(ACTIONS_HEADING) {
        Part::Actions
    } else if is(QUESTIONS_HEADING) {
        Part::Questions
    } else {
        Part::Other
    }
}

const DATE_WORDS: &[&str] = &["term", "week", "today", "tomorrow", "tonight", "christmas", "easter", "holidays"];

/// A line of Key dates must name a day, a date, a time, a numbered term or week, or a holiday.
/// "Next year's prep starts in terms." names none of them.
fn is_date(text: &str) -> bool {
    let numbered = words(text).iter().any(|w| number_word(w).is_some());
    !days(text).is_empty() || text.chars().any(|c| c.is_ascii_digit()) || (has_phrase(text, DATE_WORDS) && (numbered || !has_phrase(text, &["term", "week"])))
}

/// What the summary of a meeting of `tokens` usually takes to write: short meetings get short minutes.
pub fn typical_new(tokens: usize) -> usize {
    (300 + tokens / 6).min(TYPICAL_NEW)
}

/// A list with quotes, the quote after a comma or a dash counted as after "|".
fn tidy_quotes(list: &str) -> String {
    list.lines()
        .filter_map(|l| {
            let l = l.trim();
            if l.contains('|') {
                return Some(l.to_string());
            }
            let i = l.find(['"', '“'])?;
            Some(format!("{} | {}", l[..i].trim_end().trim_end_matches([',', ':', '-', '—', ' ']), &l[i..]))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The job list as the model wrote it, made readable for `add_list`: a quote after a comma instead of after
/// "|" still counts, and a job addressed to "you" is dropped.
fn tidy_jobs(jobs: &str) -> String {
    jobs.lines()
        .filter_map(|l| {
            let l = l.trim();
            let line = if l.contains('|') {
                l.to_string()
            } else {
                let i = l.find(['"', '“'])?;
                format!("{} | {}", l[..i].trim_end().trim_end_matches([',', ':', '-', ' ']), &l[i..])
            };
            let (job, shown) = line.split_once('|').unwrap_or((&line, ""));
            if has_phrase(job, &["you", "your"]) {
                return None;
            }
            // "Download the resources — owner not confirmed | …" → "Download the resources (?) | …"
            Some(match job.rsplit_once(['—', '–']) {
                Some((task, who)) => {
                    let who = who.trim().trim_end_matches('.').trim_matches(['(', ')', '[', ']', ' ']);
                    let who = if who.is_empty() || who.eq_ignore_ascii_case("owner not confirmed") { "?" } else { who };
                    format!("{} ({who}) |{shown}", task.trim())
                }
                None => line.clone(),
            })
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// "Get one of those." doesn't say what to do.
fn vague_job(text: &str) -> bool {
    const POINTING: &[&str] = &["those", "these", "that", "this", "thing", "things", "stuff", "one", "them", "it"];
    let pointing: HashSet<String> = POINTING.iter().map(|p| stem(p)).collect();
    content(text).iter().filter(|w| !pointing.contains(*w)).count() < 2
}

/// Two jobs about the same thing: most words of the shorter one are in the other.
fn same_job(a: &str, b: &str) -> bool {
    let (ca, cb) = (content(a), content(b));
    let short = ca.len().min(cb.len());
    short >= 2 && ca.intersection(&cb).count() * 3 >= short * 2
}

/// The model's own "(please check)" stays; numbers and names that aren't in the transcript get ours.
fn checks(text: &str, lines: &[Source], known: &str) -> Vec<String> {
    let mut c = to_check(text, lines, known);
    c.retain(|x| !x.starts_with('“'));
    if text.to_lowercase().contains("please check") { Vec::new() } else { c }
}

/// The lines a job the model wrote without a quote is about: a line with a job cue that shares most of its words.
fn job_said(text: &str, lines: &[Source]) -> Option<Range<usize>> {
    let want = content(text);
    if want.len() < 2 {
        return None;
    }
    (0..lines.len())
        .map(|i| i.saturating_sub(1)..(i + 2).min(lines.len()))
        .filter(|r| said(&lines[r.clone()], ACTION_CUES))
        .map(|r| {
            let have = content(&text_of(&lines[r.clone()]));
            (want.intersection(&have).count(), r)
        })
        .filter(|(n, _)| *n * 2 >= want.len() && *n >= 2)
        .max_by_key(|(n, _)| *n)
        .map(|(_, r)| r)
}

impl Minutes {
    /// Reads the model's summary (`raw`) and the follow-up job list (`jobs`) into checked minutes.
    pub fn from_brief(raw: &str, cut: bool, jobs: &str, jobs_cut: bool, decided: &str, lines: &[Source], known: &str, tpl: &Template) -> Minutes {
        let mut m = Minutes::default();
        // Decisions with their words first: they are checked against the transcript.
        m.add_list(Kind::Decision, &tidy_quotes(decided), false, lines, known, 1);
        // The jobs with their words come first: they are checked against the transcript.
        m.add_list(Kind::Action, &tidy_jobs(jobs), jobs_cut, lines, known, 1);
        m.items.retain(|i| i.kind != Kind::Action || (!has_phrase(&i.text, &["you", "your"]) && !vague_job(&i.text)));
        // Jobs written without the words that show them still count if somebody spoke of them.
        for l in jobs.lines().map(strip_marker).filter(|l| !l.is_empty() && !l.contains(['"', '“', '|']) && !l.eq_ignore_ascii_case("none")) {
            m.brief_job(l, lines, known);
        }
        let mut part = Part::Other;
        let mut overview = Vec::new();
        let mut rows: Vec<&str> = raw.lines().collect();
        if cut {
            rows.pop(); // the last line may stop halfway
        }
        for row in rows {
            let l = row.trim();
            if l.is_empty() {
                continue;
            }
            if l.starts_with('#') {
                part = part_of(l, tpl);
                continue;
            }
            let text = strip_marker(l).trim();
            if text.is_empty() || text.trim_end_matches('.').eq_ignore_ascii_case(NONE.trim_end_matches('.')) || text.eq_ignore_ascii_case("none") {
                continue;
            }
            match part {
                Part::Overview => overview.push(text.to_string()),
                Part::Points => m.brief_point(text, lines, known),
                Part::Dates => m.brief_date(text, lines, known),
                Part::Decisions => m.brief_item(Kind::Decision, text, lines, known),
                Part::Actions => m.brief_job(text, lines, known),
                Part::Questions => m.brief_item(Kind::Question, text, lines, known),
                Part::Other => {}
            }
        }
        m.set_overview(&overview.join(" "), lines, known);
        m.add_carried_motions(lines);
        m
    }

    fn brief_point(&mut self, text: &str, lines: &[Source], known: &str) {
        let (title, body) = match text.strip_prefix("**").and_then(|r| r.split_once("**")) {
            Some((t, b)) => (t.trim().trim_end_matches(':').trim().to_string(), b.trim().trim_start_matches(':').trim()),
            None => match text.split_once(": ") {
                Some((t, b)) if words(t).len() <= 5 => (t.trim().to_string(), b.trim()),
                _ => (String::new(), text),
            },
        };
        let body = tidy_sentence(&drop_invented_currency(body, lines));
        let repeat = self.topics.iter().any(|t| covered_by(&body, &t.text));
        if self.topics.len() >= MAX_POINTS || says_nothing(&body) || has_phrase(&body, PRIVATE) || repeat {
            return;
        }
        let check = checks(&body, lines, known);
        self.topics.push(Topic { title: tidy_title(&title), text: impersonal(&body), check });
    }

    fn brief_date(&mut self, text: &str, lines: &[Source], known: &str) {
        let text = tidy_sentence(text);
        if self.dates.len() >= MAX_DATES || !is_date(&text) || self.dates.iter().any(|(d, _)| covered_by(&text, d)) {
            return;
        }
        let check = checks(&text, lines, known);
        self.dates.push((text, check));
    }

    fn brief_item(&mut self, kind: Kind, text: &str, lines: &[Source], known: &str) {
        let text = impersonal(&tidy_sentence(&drop_invented_currency(text, lines)));
        let count = self.items.iter().filter(|i| i.kind == kind).count();
        let bad = match kind {
            // "Teachers need more time." is a wish, not a decision.
            Kind::Decision => WISHES.iter().any(|w| text.starts_with(w)),
            Kind::Question => count >= MAX_OPEN || !text.contains('?') || has_phrase(&text, &["you", "your", "someone"]),
            Kind::Action => false,
        };
        let repeat = |i: &Item| i.kind == kind && (covered_by(&text, &i.text) || (kind == Kind::Decision && same_job(&text, &i.text)));
        if bad || says_nothing(&text) || self.items.iter().any(repeat) {
            return;
        }
        let check = checks(&text, lines, known);
        self.items.push(Item { kind, text, who: String::new(), check });
    }

    /// A job from the summary's own list: kept if it isn't already listed and somebody spoke of it.
    fn brief_job(&mut self, text: &str, lines: &[Source], known: &str) {
        let (job, named) = match text.rsplit_once(['—', '–']) {
            Some((j, w)) => (j.trim(), w.trim()),
            None => split_owner(text),
        };
        let named = named.trim_end_matches('.').trim_matches(['(', ')', ' ']);
        let named = if named.eq_ignore_ascii_case("owner not confirmed") || has_phrase(named, &["you", "someone", "everyone"]) { "" } else { named };
        if has_phrase(job, &["you", "your"]) {
            return;
        }
        let job = impersonal(&plain_start(&tidy_sentence(&drop_invented_currency(job, lines))));
        let jobs = self.items.iter().filter(|i| i.kind == Kind::Action).count();
        if jobs >= MAX_ACTIONS || says_nothing(&job) || vague_job(&job) || self.items.iter().any(|i| i.kind == Kind::Action && same_job(&job, &i.text)) {
            return;
        }
        let Some(at) = job_said(&job, lines) else { return };
        let near = &lines[at.start.saturating_sub(2)..(at.end + 2).min(lines.len())];
        // The name the model gave, if it was said nearby; otherwise whoever offered.
        let offered: &[Source] = if named.is_empty() { &lines[at.clone()] } else { &[] };
        let who = owner(named, &job, offered, near, known);
        let check = checks(&job, lines, known);
        let text = if who.is_empty() { job } else { job.trim_end_matches('.').to_string() };
        self.items.push(Item { kind: Kind::Action, text, who, check });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates;

    fn src(texts: &[&str]) -> Vec<Source> {
        texts.iter().enumerate().map(|(i, t)| Source { start_ms: Some(i as u64 * 1000), speaker: None, text: t.to_string() }).collect()
    }

    #[test]
    fn the_prompt_fits_the_kind_of_meeting() {
        let staff = prompt(templates::by_id(Some("staff")), Some(("TRANSCRIPT", false)), 1);
        assert!(staff.starts_with("You are writing minutes of a school staff meeting.") && staff.ends_with("Input:\nTRANSCRIPT"));
        assert!(prompt(templates::by_id(None), None, 3).contains("give each of the 3 parts about 3 bullets"));
        assert!(prompt(templates::by_id(None), None, 1).starts_with("Now write the minutes of a school staff meeting.\nWrite them from your notes"));
        assert!(notes_first("T", templates::by_id(None), 3).contains("It is in 3 parts.\n---\nT\n---\nFirst, take notes on Part 1 only."));
        assert!(staff.contains("## Key points") && staff.contains("yard duties"));
        let council = prompt(templates::by_id(Some("council")), None, 1);
        assert!(council.contains("## Business discussed") && council.contains("motion"));
        for t in templates::TEMPLATES {
            assert!(!t.called.is_empty() && !t.covers.is_empty(), "{}", t.id);
        }
    }

    #[test]
    fn a_summary_is_tidied() {
        let lines = src(&[
            "attendance is essential so next year we're increasing from five hundred to seven",
            "I can follow up by email with the agenda",
            "maybe we can give the relief teachers access to the videos as well",
            "we're going to meet on Wednesday the 16th",
            "he is in the French bag",
        ]);
        let raw = "## Overview\nStaff met about the French program. Fees and planning were discussed.\n\n## Key points\n\
- **Attendance and fees:** Attendance is essential, and next year's fee goes from 500 to 700 (please check).\n\
- **Fees:** Attendance is essential, and next year's fee goes from 500 to 700 (please check).\n\
- **Planning time:** Teachers plan at home.\n\n## Key dates\n- Wednesday the 16th: next meeting\n- Next year's prep starts in terms.\n- In the French bag\n- Excursion in week three\n\n\
## Decisions\nNone recorded.\n\n## Action items\n- Follow up by email with the agenda — owner not confirmed\n- Paint the hall — you\n\n\
## Open questions\n- What did you think of it?\n- How will planning time work?\n- How will planning time work?\n";
        let jobs = "- Give the relief teachers access to the videos (?), \"maybe we can give the relief teachers access to the videos\"\n\
- Review other feedback if you want (?) | \"I can follow up by email with the agenda\"\n\
- Follow up by email with the agenda — (owner not confirmed) | \"I can follow up by email with the agenda\"";
        let md = Minutes::from_brief(raw, false, jobs, false, "NONE", &lines, "", templates::by_id(Some("staff"))).finish(templates::by_id(Some("staff")), None);
        assert!(md.contains("from 500 to 700 (please check)"), "{md}");
        assert_eq!(md.matches("500 to 700").count(), 1, "{md}");
        assert!(md.contains("## Key dates\n- Wednesday the 16th: next meeting.\n- Excursion in week three. (please check: three)\n\n"), "{md}");
        assert!(!md.contains("French bag"), "{md}");
        assert!(md.contains("## Action items\n- Give the relief teachers access to the videos — owner not confirmed\n- Follow up by email with the agenda — owner not confirmed\n\n"), "{md}");
        assert!(!md.contains("Paint"), "{md}");
        assert!(md.ends_with("## Open questions\n- How will planning time work?"), "{md}");
        assert!(!md.contains("(please check: Attendance") && !md.contains("Review"), "{md}");
        assert!(vague_job("Get one of those.") && !vague_job("Get a pencil grip."));
        assert!(same_job("Talk to the learning support teacher about Leo's writing", "Ask the learning support teacher to have a look at his writing"));
        assert!(!is_date("Next year's prep starts in terms.") && is_date("Term four starts.") && is_date("The second of September"));
    }
}

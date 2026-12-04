//! Experimental "evidence rows" route to minutes (design from the 3 Dec round table).
//!
//! Instead of writing prose minutes, the model lists rows — fact, proposal, decision, action or open
//! question — each citing the numbered transcript turn (T3) or note line (N2) it came from, with a short
//! verbatim quote for decisions, actions and anything with a number. Code then checks every row against
//! the cited line and renders the minutes. Rows that fail a check are not dropped: they go to a visible
//! "Needs check" section. A correct quote proves copying, not agreement, so proposal-vs-decision stays the
//! model's call; numbers and owners are checked by code.

use serde::Deserialize;

use crate::prepare::{self, Line};

/// Rows the model may write in one pass (keeps the decode inside the time budget).
pub const MAX_ROWS: usize = 12;
/// Share of a quote's content words that must appear in the cited line (±1 turn).
const QUOTE_RECALL: f32 = 0.7;

/// A numbered source line: "T4" (transcript turn) or "N2" (teacher's note line).
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub id: String,
    pub speaker: Option<String>,
    pub text: String,
}

/// Transcript turns as the model sees them: fillers dropped, one speaker's lines merged, numbered.
pub fn number_turns(lines: &[Line]) -> Vec<Source> {
    let mut out: Vec<Source> = Vec::new();
    for l in lines {
        let text = l.text.trim();
        if text.is_empty() || prepare::is_filler(text) {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.speaker.as_deref() == l.speaker => {
                last.text.push(' ');
                last.text.push_str(text);
            }
            _ => out.push(Source { id: format!("T{}", out.len() + 1), speaker: l.speaker.map(str::to_string), text: text.to_string() }),
        }
    }
    out
}

/// The teacher's notes, one source per non-empty line.
pub fn number_notes(notes: &str) -> Vec<Source> {
    notes
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .enumerate()
        .map(|(i, l)| Source { id: format!("N{}", i + 1), speaker: None, text: l.to_string() })
        .collect()
}

pub fn prompt(title: &str, turns: &[Source], notes: &[Source]) -> String {
    let mut s = String::from(
        "The transcript below was made by speech recognition, so some words are misheard. \"You\" is the staff \
member who recorded the meeting. Labels like \"Speaker 3\" are voices, not names: if a speaker is called by \
name, use the name.\n\n",
    );
    s.push_str(&format!(
        "List what this school meeting (\"{title}\") contains as JSON objects, one per line, at most {MAX_ROWS} lines, \
and nothing else. Each line looks like this:\n\
{{\"kind\": \"action\", \"topic\": \"<agenda item>\", \"cite\": \"T7\", \"owner\": \"<name>\", \"text\": \"<one short sentence>\", \"due\": \"<deadline or null>\", \"quote\": \"<words copied from T7>\"}}\n\
Rules:\n\
- kind: \"decision\" only if the group clearly agreed or someone confirmed a plan; \"action\" when a person says \
they will do something or accepts a task; \"proposal\" for ideas said with \"should\", \"maybe\" or \"I think\"; \
\"open\" for questions left unanswered or put off to later; otherwise \"fact\".\n\
- topic: 2-4 words naming the agenda item. Use exactly the same topic for every line about the same item.\n\
- cite: the T or N number the line comes from.\n\
- owner: for actions, who will do it, as named in the meeting; otherwise null.\n\
- text: one short sentence in plain words. Keep numbers, dates and names exactly as said.\n\
- due: the deadline if one was said, otherwise null.\n\
- quote: for decisions, actions and any line with a number, copy 4-12 words exactly from the cited line; otherwise null.\n\
- Prefer the teacher's notes (N) for the spelling of names and words. Skip anything garbled.\n\n"
    ));
    if !notes.is_empty() {
        s.push_str("Teacher's notes:\n");
        for n in notes {
            s.push_str(&format!("{}: {}\n", n.id, n.text));
        }
        s.push('\n');
    }
    s.push_str("Transcript:\n");
    for t in turns {
        let who = t.speaker.as_deref().unwrap_or("Speaker");
        s.push_str(&format!("{} {who}: {}\n", t.id, t.text));
    }
    s
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Row {
    pub kind: String,
    #[serde(default)]
    pub topic: String,
    #[serde(default)]
    pub cite: String,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub due: Option<String>,
    #[serde(default)]
    pub quote: Option<String>,
}

/// Reads one JSON object per line; anything that doesn't parse is skipped.
pub fn parse_rows(output: &str) -> Vec<Row> {
    output
        .lines()
        .map(|l| l.trim().trim_end_matches(','))
        .filter(|l| l.starts_with('{') && l.ends_with('}'))
        .filter_map(|l| serde_json::from_str::<Row>(l).ok())
        .map(|mut r| {
            r.kind = r.kind.trim().to_lowercase();
            let null = |v: &Option<String>| v.as_deref().map(str::trim).is_none_or(|s| s.is_empty() || s.eq_ignore_ascii_case("null") || s.eq_ignore_ascii_case("none"));
            if null(&r.owner) {
                r.owner = None;
            }
            if null(&r.due) {
                r.due = None;
            }
            if null(&r.quote) {
                r.quote = None;
            }
            r
        })
        .filter(|r| !r.text.trim().is_empty())
        .take(MAX_ROWS)
        .collect()
}

/// A row after the code checks.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    pub row: Row,
    /// Why it needs a person to check it (None = passed).
    pub problem: Option<String>,
}

const STOP: &[&str] = &[
    "the", "and", "for", "are", "was", "were", "that", "this", "with", "you", "your", "our", "but", "not", "have", "has",
    "had", "can", "will", "all", "its", "it's", "they", "them", "then", "than", "from", "into", "out", "yeah", "okay",
    "um", "uh", "mm", "just", "like", "also", "very", "really", "there", "here", "what", "which", "who", "how", "when",
];

fn norm(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() || c == '\'' || c.is_whitespace() { c.to_ascii_lowercase() } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn content_words(s: &str) -> Vec<String> {
    norm(s).split(' ').filter(|w| w.len() > 2 && !STOP.contains(w)).map(str::to_string).collect()
}

fn digits(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_ascii_digit()).filter(|d| !d.is_empty()).map(str::to_string).collect()
}

/// Capitalised words after the first one ("Vincent", "Friday"), compared case-insensitively.
fn names(s: &str) -> Vec<String> {
    s.split_whitespace()
        .skip(1)
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| w.chars().next().is_some_and(char::is_uppercase))
        .map(str::to_lowercase)
        .collect()
}

/// The cited line plus its neighbours (turns only), lower-cased and normalised.
fn window(cite: &str, sources: &[Source]) -> Option<(String, Option<String>)> {
    let i = sources.iter().position(|s| s.id.eq_ignore_ascii_case(cite.trim()))?;
    let speaker = sources[i].speaker.clone();
    let lo = if cite.trim().starts_with(['T', 't']) { i.saturating_sub(1) } else { i };
    let hi = if cite.trim().starts_with(['T', 't']) { (i + 1).min(sources.len() - 1) } else { i };
    let text = sources[lo..=hi].iter().map(|s| format!("{} {}", s.speaker.as_deref().unwrap_or(""), s.text)).collect::<Vec<_>>().join(" ");
    Some((norm(&text), speaker))
}

fn quote_matches(quote: &str, win: &str, exact: bool) -> bool {
    let q = norm(quote);
    if q.is_empty() {
        return false;
    }
    if exact {
        return win.contains(&q);
    }
    let words = content_words(quote);
    let found = words.iter().filter(|w| win.split(' ').any(|x| x == w.as_str())).count();
    let recall_ok = words.is_empty() || found as f32 / words.len() as f32 >= QUOTE_RECALL;
    let digits_ok = digits(quote).iter().all(|d| win.contains(d.as_str()));
    let names_ok = names(quote).iter().all(|n| win.contains(n.as_str()));
    recall_ok && digits_ok && names_ok
}

/// Checks one row against its cited line. Never drops: problems are reported for "Needs check".
pub fn check(row: Row, turns: &[Source], notes: &[Source]) -> Checked {
    let needs_quote = matches!(row.kind.as_str(), "decision" | "action") || !digits(&row.text).is_empty();
    let all: Vec<Source> = notes.iter().chain(turns.iter()).cloned().collect();
    let Some((win, speaker)) = window(&row.cite, if row.cite.trim().starts_with(['N', 'n']) { notes } else { turns }).or_else(|| window(&row.cite, &all)) else {
        let problem = needs_quote.then(|| format!("cites {} which doesn't exist", if row.cite.is_empty() { "nothing" } else { &row.cite }));
        return Checked { row, problem };
    };
    let exact = row.cite.trim().starts_with(['N', 'n']);
    if needs_quote {
        match &row.quote {
            None => return Checked { problem: Some("no quote from the meeting".into()), row },
            Some(q) if !quote_matches(q, &win, exact) => {
                return Checked { problem: Some(format!("quote not found in {}", row.cite)), row };
            }
            _ => {}
        }
        // Every number in the sentence must be in the cited line(s).
        if let Some(d) = digits(&row.text).into_iter().find(|d| !win.contains(d.as_str())) {
            return Checked { problem: Some(format!("{d} isn't in {}", row.cite)), row };
        }
    }
    if row.kind == "action" {
        let owner_ok = match row.owner.as_deref() {
            None => false,
            Some(o) => {
                let o = norm(o);
                speaker.as_deref().is_some_and(|s| norm(s) == o) || o.split(' ').all(|part| win.split(' ').any(|w| w == part))
            }
        };
        if !owner_ok {
            let mut row = row;
            let was = row.owner.take().unwrap_or_else(|| "nobody".into());
            return Checked { problem: Some(format!("owner \"{was}\" not found in {}", row.cite)), row };
        }
    }
    Checked { row, problem: None }
}

fn bullets(items: Vec<String>) -> String {
    if items.is_empty() { "Not discussed.\n".to_string() } else { items.into_iter().map(|i| format!("* {i}\n")).collect() }
}

fn sentence(s: &str) -> String {
    let s = s.trim().trim_end_matches('.');
    format!("{s}.")
}

/// Staff-meeting layout rendered from checked rows.
pub fn render_staff(rows: &[Checked]) -> String {
    let ok: Vec<&Row> = rows.iter().filter(|c| c.problem.is_none()).map(|c| &c.row).collect();
    let mut topics: Vec<String> = Vec::new();
    for r in &ok {
        let t = r.topic.trim();
        if !t.is_empty() && !topics.iter().any(|x| x.eq_ignore_ascii_case(t)) {
            topics.push(t.to_string());
        }
    }
    let mut out = String::from("## Overview\n");
    if topics.is_empty() {
        out.push_str("Not discussed.\n");
    } else {
        out.push_str(&format!("The meeting covered {}.", join_and(&topics.iter().map(|t| t.to_lowercase()).collect::<Vec<_>>())));
        if let Some(d) = ok.iter().find(|r| r.kind == "decision") {
            out.push_str(&format!(" Agreed: {}", sentence(&lowercase_first(&d.text))));
        }
        out.push('\n');
    }
    out.push_str("\n## Key points\n");
    let key: Vec<String> = topics
        .iter()
        .filter_map(|t| {
            let parts: Vec<String> = ok
                .iter()
                .filter(|r| r.topic.trim().eq_ignore_ascii_case(t) && matches!(r.kind.as_str(), "fact" | "proposal"))
                .map(|r| if r.kind == "proposal" { format!("Suggested: {}", sentence(&lowercase_first(&r.text))) } else { sentence(&r.text) })
                .collect();
            (!parts.is_empty()).then(|| format!("**{t}**: {}", parts.join(" ")))
        })
        .collect();
    out.push_str(&bullets(key));
    out.push_str("\n## Decisions\n");
    out.push_str(&bullets(ok.iter().filter(|r| r.kind == "decision").map(|r| sentence(&r.text)).collect()));
    out.push_str("\n## Action items\n");
    out.push_str(&bullets(
        ok.iter()
            .filter(|r| r.kind == "action")
            .map(|r| format!("**{}** — {} — {}", r.owner.as_deref().unwrap_or("unassigned"), r.text.trim().trim_end_matches('.'), r.due.as_deref().unwrap_or("no date")))
            .collect(),
    ));
    out.push_str("\n## Follow-ups and open questions\n");
    out.push_str(&bullets(ok.iter().filter(|r| r.kind == "open").map(|r| sentence(&r.text)).collect()));
    let check: Vec<String> = rows
        .iter()
        .filter_map(|c| c.problem.as_ref().map(|p| format!("{} *({p})*", sentence(&c.row.text))))
        .collect();
    if !check.is_empty() {
        out.push_str("\n## Needs check\n");
        out.push_str(&bullets(check));
    }
    out.trim_end().to_string()
}

fn lowercase_first(s: &str) -> String {
    let s = s.trim();
    let mut c = s.chars();
    match (c.next(), s.split_whitespace().next()) {
        // Keep names and "I" capitalised: only lower a first word that isn't all-caps-ish or a name we can't know.
        (Some(f), Some(w)) if f.is_uppercase() && w.len() > 1 && w.chars().skip(1).all(char::is_lowercase) && STARTERS.contains(&w.to_lowercase().as_str()) => {
            f.to_lowercase().chain(c).collect()
        }
        _ => s.to_string(),
    }
}

const STARTERS: &[&str] = &["the", "a", "an", "every", "all", "each", "there", "it", "this", "that", "we", "staff", "students"];

fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        _ => format!("{} and {}", items[..items.len() - 1].join(", "), items[items.len() - 1]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turns() -> Vec<Source> {
        let lines = [
            Line { start_ms: None, speaker: Some("You"), text: "Next, the athletics carnival on the 21st." },
            Line { start_ms: None, speaker: Some("Speaker 3"), text: "The bus is booked. We still need parent helpers, maybe six." },
            Line { start_ms: None, speaker: Some("You"), text: "Great, Eleanor, can you do that this week?" },
            Line { start_ms: None, speaker: Some("Speaker 2"), text: "Yep, this week." },
            Line { start_ms: None, speaker: Some("Speaker 3"), text: "The equity budget should cover the CRT, I think." },
        ];
        number_turns(&lines)
    }

    fn row(kind: &str, cite: &str, text: &str, quote: Option<&str>, owner: Option<&str>) -> Row {
        Row { kind: kind.into(), topic: "Athletics carnival".into(), cite: cite.into(), owner: owner.map(Into::into), text: text.into(), due: None, quote: quote.map(Into::into) }
    }

    #[test]
    fn turns_and_notes_are_numbered() {
        let t = turns();
        assert_eq!(t[0].id, "T1");
        assert_eq!(t[3].speaker.as_deref(), Some("Speaker 2"));
        assert_eq!(number_notes("Book hall\n\nBus 9am")[1].id, "N2");
    }

    #[test]
    fn rows_are_parsed_leniently() {
        let out = "```json\n{\"kind\": \"Action\", \"topic\": \"Carnival\", \"cite\": \"T3\", \"owner\": \"Eleanor\", \"text\": \"Put it in the newsletter\", \"due\": \"null\", \"quote\": \"Eleanor, can you do that\"},\nnot json\n{\"kind\": \"fact\", \"text\": \"\"}\n```";
        let rows = parse_rows(out);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, "action");
        assert_eq!(rows[0].due, None);
    }

    #[test]
    fn quotes_numbers_and_owners_are_checked() {
        let t = turns();
        // Paraphrased but close quote, owner named in the window: passes.
        let ok = check(row("action", "T4", "Eleanor puts the helper request in the newsletter", Some("Eleanor, can you do that this week"), Some("Eleanor")), &t, &[]);
        assert_eq!(ok.problem, None, "{ok:?}");
        // Invented number.
        let bad = check(row("fact", "T2", "Eight parent helpers are needed", None, None), &t, &[]);
        assert_eq!(bad.problem, None, "facts without digits need no quote");
        let bad = check(row("fact", "T2", "8 parent helpers are needed", Some("we still need parent helpers"), None), &t, &[]);
        assert!(bad.problem.as_deref().unwrap().contains("8 isn't in T2"), "{bad:?}");
        // Quote that isn't in the cited line.
        let bad = check(row("decision", "T2", "The carnival is cancelled", Some("the carnival is cancelled"), None), &t, &[]);
        assert!(bad.problem.as_deref().unwrap().contains("quote not found"));
        // Owner nobody mentioned.
        let bad = check(row("action", "T4", "Book the bus", Some("Yep, this week"), Some("Millie")), &t, &[]);
        assert!(bad.problem.as_deref().unwrap().contains("owner \"Millie\""), "{bad:?}");
        // Missing cite.
        let bad = check(row("decision", "T99", "x", Some("y"), None), &t, &[]);
        assert!(bad.problem.as_deref().unwrap().contains("doesn't exist"));
    }

    #[test]
    fn rendering_never_drops_and_groups_by_topic() {
        let t = turns();
        let rows = vec![
            check(row("fact", "T2", "The bus is booked", None, None), &t, &[]),
            check(row("proposal", "T5", "The equity budget should cover the CRT", None, None), &t, &[]),
            check(row("action", "T4", "Put the helper request in the newsletter", Some("can you do that this week"), Some("Eleanor")), &t, &[]),
            check(row("decision", "T2", "The carnival is cancelled", Some("the carnival is cancelled"), None), &t, &[]),
        ];
        let md = render_staff(&rows);
        assert!(md.contains("**Athletics carnival**: The bus is booked. Suggested: the equity budget should cover the CRT."), "{md}");
        assert!(md.contains("**Eleanor** — Put the helper request in the newsletter — no date"));
        assert!(md.contains("## Decisions\nNot discussed."));
        assert!(md.contains("## Needs check\n* The carnival is cancelled. *(quote not found in T2)*"), "{md}");
    }
}

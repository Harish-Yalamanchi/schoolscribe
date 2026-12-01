//! Ask: questions about one meeting or all kept meetings, answered by the local summary model
//! from numbered sources (transcript moments, the teacher's notes, saved minutes).
//!
//! Each meeting is cut into passages. If everything fits the model's budget it is all sent, in
//! order; otherwise the passages that best match the question (BM25 keyword ranking) are picked
//! until the budget is used. The model must cite sources as [n]; citations that don't match a
//! source are removed.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

/// Characters of source text sent to the model (≈ 3,000 tokens; keeps the answer quick on a laptop
/// and well inside the 8k context next to the instructions and the answer).
pub const BUDGET_CHARS: usize = 12_000;
/// Passages are about this long.
const PASSAGE_CHARS: usize = 700;
/// A pause this long in the transcript starts a new passage.
const GAP_MS: u64 = 90_000;
pub const MAX_QUESTION_CHARS: usize = 500;
pub const ANSWER_MAX_TOKENS: usize = 450;
pub const NOT_FOUND: &str = "I couldn't find that in the meetings.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SourceKind {
    Transcript,
    Notes,
    Summary,
}

/// One transcript line as stored.
pub struct Line<'a> {
    pub start_ms: u64,
    pub speaker: Option<&'a str>,
    pub text: &'a str,
}

/// Everything kept about one meeting.
pub struct Material<'a> {
    pub meeting_id: &'a str,
    /// e.g. "Staff meeting (Tue 24 Nov)"
    pub label: &'a str,
    pub lines: Vec<Line<'a>>,
    pub notes: Option<&'a str>,
    pub summary: Option<&'a str>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Passage {
    pub meeting_id: String,
    pub label: String,
    pub kind: SourceKind,
    /// Where the passage starts in the recording (transcript passages only).
    pub start_ms: Option<u64>,
    pub text: String,
}

fn stamp(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

/// Packs pieces into passages of about `PASSAGE_CHARS` (a long piece is its own passage).
fn pack(pieces: impl Iterator<Item = String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for p in pieces {
        let p = p.trim();
        if p.is_empty() {
            continue;
        }
        if !cur.is_empty() && cur.len() + p.len() + 1 > PASSAGE_CHARS {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push('\n');
        }
        cur.push_str(p);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Cuts one meeting into passages, in reading order: summary, notes, then transcript.
pub fn passages(m: &Material) -> Vec<Passage> {
    let mk = |kind, start_ms, text: String| Passage {
        meeting_id: m.meeting_id.to_string(),
        label: m.label.to_string(),
        kind,
        start_ms,
        text,
    };
    let mut out = Vec::new();
    if let Some(summary) = m.summary {
        // One passage per "## Section" (sections are short), split further if long.
        let mut sections: Vec<String> = Vec::new();
        for line in summary.lines() {
            if line.starts_with('#') || sections.is_empty() {
                sections.push(String::new());
            }
            let cur = sections.last_mut().expect("pushed above");
            cur.push_str(line);
            cur.push('\n');
        }
        for s in sections {
            for p in pack(s.lines().map(str::to_string)) {
                out.push(mk(SourceKind::Summary, None, p));
            }
        }
    }
    if let Some(notes) = m.notes {
        for p in pack(notes.split("\n\n").map(str::to_string)) {
            out.push(mk(SourceKind::Notes, None, p));
        }
    }
    let mut cur = String::new();
    let mut cur_start = 0;
    let mut last_ms = 0;
    for l in &m.lines {
        let text = l.text.trim();
        if text.is_empty() {
            continue;
        }
        let who = l.speaker.map(|s| format!("{s}: ")).unwrap_or_default();
        let line = format!("[{}] {who}{text}", stamp(l.start_ms));
        let gap = l.start_ms.saturating_sub(last_ms) > GAP_MS;
        if !cur.is_empty() && (cur.len() + line.len() + 1 > PASSAGE_CHARS || gap) {
            out.push(mk(SourceKind::Transcript, Some(cur_start), std::mem::take(&mut cur)));
        }
        if cur.is_empty() {
            cur_start = l.start_ms;
        } else {
            cur.push('\n');
        }
        cur.push_str(&line);
        last_ms = l.start_ms;
    }
    if !cur.is_empty() {
        out.push(mk(SourceKind::Transcript, Some(cur_start), cur));
    }
    out
}

const STOPWORDS: &[&str] = &[
    "a", "about", "after", "all", "an", "and", "any", "are", "as", "at", "be", "been", "but", "by", "can", "could", "did",
    "do", "does", "for", "from", "had", "has", "have", "he", "her", "his", "how", "i", "if", "in", "is", "it", "its",
    "me", "meeting", "meetings", "my", "of", "on", "or", "our", "she", "so", "that", "the", "their", "them", "there",
    "they", "this", "to", "us", "was", "we", "were", "what", "when", "where", "which", "who", "why", "will", "with",
    "would", "you", "your", "said", "say", "says", "tell", "told",
];

fn terms(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .map(|w| w.trim_matches('\'').to_lowercase())
        .map(|w| w.strip_suffix("'s").map(str::to_string).unwrap_or(w))
        .filter(|w| !w.is_empty() && !STOPWORDS.contains(&w.as_str()))
        .collect()
}

/// BM25 score of each passage for the question.
fn bm25(passages: &[Passage], question: &str) -> Vec<f32> {
    let (k1, b) = (1.2f32, 0.75f32);
    let q: HashSet<String> = terms(question).into_iter().collect();
    let docs: Vec<Vec<String>> = passages.iter().map(|p| terms(&p.text)).collect();
    let n = docs.len().max(1) as f32;
    let avg = docs.iter().map(Vec::len).sum::<usize>() as f32 / n;
    let mut df: HashMap<&str, usize> = HashMap::new();
    for d in &docs {
        for t in d.iter().map(String::as_str).collect::<HashSet<_>>() {
            if q.contains(t) {
                *df.entry(t).or_default() += 1;
            }
        }
    }
    docs.iter()
        .map(|d| {
            let len = d.len() as f32;
            q.iter()
                .map(|t| {
                    let f = d.iter().filter(|w| *w == t).count() as f32;
                    if f == 0.0 {
                        return 0.0;
                    }
                    let df = *df.get(t.as_str()).unwrap_or(&0) as f32;
                    let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
                    idf * f * (k1 + 1.0) / (f + k1 * (1.0 - b + b * len / avg.max(1.0)))
                })
                .sum()
        })
        .collect()
}

/// The passages sent to the model, in their original order. Everything if it fits `budget`;
/// otherwise the best matches for the question that fit (passages matching no word are left out,
/// except minutes, which are a good fallback for broad questions).
pub fn select(all: Vec<Passage>, question: &str, budget: usize) -> Vec<Passage> {
    let total: usize = all.iter().map(|p| p.text.len()).sum();
    if total <= budget {
        return all;
    }
    let scores = bm25(&all, question);
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]).then(a.cmp(&b)));
    let mut used = 0;
    let mut keep = vec![false; all.len()];
    for &i in &order {
        if scores[i] <= 0.0 {
            break;
        }
        if used + all[i].text.len() <= budget {
            used += all[i].text.len();
            keep[i] = true;
        }
    }
    for (i, p) in all.iter().enumerate() {
        if !keep[i] && p.kind == SourceKind::Summary && used + p.text.len() <= budget {
            used += p.text.len();
            keep[i] = true;
        }
    }
    all.into_iter().zip(keep).filter_map(|(p, k)| k.then_some(p)).collect()
}

fn source_heading(p: &Passage) -> String {
    match (p.kind, p.start_ms) {
        (SourceKind::Transcript, Some(ms)) => format!("{} — transcript from {}", p.label, stamp(ms)),
        (SourceKind::Transcript, None) => format!("{} — transcript", p.label),
        (SourceKind::Notes, _) => format!("{} — the teacher's notes", p.label),
        (SourceKind::Summary, _) => format!("{} — saved minutes", p.label),
    }
}

pub fn prompt(question: &str, sources: &[Passage]) -> String {
    let mut s = String::from(
        "You answer a teacher's question about their school meetings, using only the numbered sources below \
(transcript excerpts, the teacher's own notes and saved minutes). Use Australian English.\n\
Rules:\n\
- Use only facts in the sources. Never invent names, dates, numbers or decisions.\n\
- After each fact, cite the source number in square brackets, like [2]. Cite only numbers listed below.\n",
    );
    s.push_str(&format!("- If the sources don't answer the question, reply exactly: {NOT_FOUND}\n"));
    s.push_str("- Keep it short: a few sentences or bullet points. No introduction.\n\nSources:\n");
    for (i, p) in sources.iter().enumerate() {
        s.push_str(&format!("[{}] {}\n{}\n\n", i + 1, source_heading(p), p.text.trim()));
    }
    s.push_str(&format!("Question: {}\nAnswer:", question.trim()));
    s
}

/// The source numbers cited in `answer` that exist (1…=n), in first-cited order.
pub fn cited(answer: &str, n: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let bytes: Vec<char> = answer.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == '[' {
            if let Some(len) = bytes[i + 1..].iter().position(|&c| c == ']') {
                let inner: String = bytes[i + 1..i + 1 + len].iter().collect();
                // "[2]", "[2, 3]", "[2][3]" all count.
                for part in inner.split([',', ';']) {
                    if let Ok(k) = part.trim().parse::<usize>() {
                        if (1..=n).contains(&k) && !out.contains(&k) {
                            out.push(k);
                        }
                    }
                }
                i += len + 1;
            }
        }
        i += 1;
    }
    out
}

/// Removes citations to sources that don't exist, and stray spaces they leave.
pub fn clean_answer(answer: &str, n: usize) -> String {
    let mut out = String::new();
    let chars: Vec<char> = answer.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '[' {
            if let Some(len) = chars[i + 1..].iter().position(|&c| c == ']') {
                let inner: String = chars[i + 1..i + 1 + len].iter().collect();
                let nums: Vec<&str> = inner.split([',', ';']).map(str::trim).collect();
                if nums.iter().all(|x| x.parse::<usize>().is_ok()) {
                    let ok: Vec<&str> = nums.into_iter().filter(|x| x.parse::<usize>().is_ok_and(|k| (1..=n).contains(&k))).collect();
                    if !ok.is_empty() {
                        out.push_str(&format!("[{}]", ok.join(", ")));
                    } else if out.ends_with(' ') {
                        out.pop();
                    }
                    i += len + 2;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn material<'a>(id: &'a str, label: &'a str, lines: Vec<Line<'a>>, notes: Option<&'a str>, summary: Option<&'a str>) -> Material<'a> {
        Material { meeting_id: id, label, lines, notes, summary }
    }

    fn line(start_ms: u64, speaker: Option<&'static str>, text: &'static str) -> Line<'static> {
        Line { start_ms, speaker, text }
    }

    #[test]
    fn passages_cover_summary_notes_and_transcript() {
        let m = material(
            "m1",
            "Staff (Tue 24 Nov)",
            vec![line(0, Some("You"), "Welcome everyone."), line(5_000, Some("Others"), "The excursion is on Friday."), line(200_000, None, "After the break.")],
            Some("Ask Sam about buses\n\nBook the hall"),
            Some("## Overview\nPlanning.\n\n## Decisions\n- Excursion Friday"),
        );
        let p = passages(&m);
        let kinds: Vec<SourceKind> = p.iter().map(|x| x.kind).collect();
        assert_eq!(kinds, vec![SourceKind::Summary, SourceKind::Summary, SourceKind::Notes, SourceKind::Transcript, SourceKind::Transcript]);
        assert!(p[1].text.starts_with("## Decisions"));
        assert_eq!(p[2].text, "Ask Sam about buses\nBook the hall");
        assert_eq!(p[3].start_ms, Some(0));
        assert!(p[3].text.contains("[00:05] Others: The excursion is on Friday."));
        // A long pause starts a new passage.
        assert_eq!(p[4].start_ms, Some(200_000));
    }

    #[test]
    fn long_transcripts_are_split_into_passages() {
        let texts: Vec<String> = (0..40).map(|i| format!("Sentence number {i} about the reading program and the budget.")).collect();
        let lines: Vec<Line> = texts.iter().enumerate().map(|(i, t)| Line { start_ms: i as u64 * 4_000, speaker: None, text: t }).collect();
        let p = passages(&material("m", "M", lines, None, None));
        assert!(p.len() > 2);
        assert!(p.iter().all(|x| x.text.len() <= PASSAGE_CHARS));
        assert_eq!(p.iter().map(|x| x.text.lines().count()).sum::<usize>(), 40);
    }

    #[test]
    fn everything_is_sent_when_it_fits() {
        let p = passages(&material("m", "M", vec![line(0, None, "hello there")], Some("notes"), None));
        assert_eq!(select(p.clone(), "anything", BUDGET_CHARS), p);
    }

    #[test]
    fn best_matches_are_picked_when_it_does_not_fit() {
        let mk = |id: &str, kind, text: &str| Passage { meeting_id: id.into(), label: id.into(), kind, start_ms: Some(0), text: text.into() };
        let all = vec![
            mk("a", SourceKind::Transcript, "We talked about the canteen roster and lunch duty for term four."),
            mk("b", SourceKind::Transcript, "The Year 7 excursion to the museum is booked for Friday the 14th."),
            mk("c", SourceKind::Transcript, "Reports are due next week; please finish the comments."),
            mk("d", SourceKind::Summary, "## Overview\nGeneral staff matters."),
        ];
        let chosen = select(all, "When is the museum excursion?", 120);
        let ids: Vec<&str> = chosen.iter().map(|p| p.meeting_id.as_str()).collect();
        assert_eq!(ids, vec!["b", "d"], "best match plus minutes as fallback, original order");
    }

    #[test]
    fn prompt_numbers_sources() {
        let p = Passage { meeting_id: "m".into(), label: "Staff (Tue 24 Nov)".into(), kind: SourceKind::Transcript, start_ms: Some(65_000), text: "[01:05] You: hi".into() };
        let n = Passage { kind: SourceKind::Notes, start_ms: None, text: "Book hall".into(), ..p.clone() };
        let s = prompt("What was booked?", &[p, n]);
        assert!(s.contains("[1] Staff (Tue 24 Nov) — transcript from 01:05\n[01:05] You: hi"));
        assert!(s.contains("[2] Staff (Tue 24 Nov) — the teacher's notes\nBook hall"));
        assert!(s.ends_with("Question: What was booked?\nAnswer:"));
    }

    #[test]
    fn citations_are_checked() {
        assert_eq!(cited("The hall is booked [2]. Buses too [1, 3] [2].", 3), vec![2, 1, 3]);
        assert_eq!(cited("Made up [7].", 3), Vec::<usize>::new());
        assert_eq!(clean_answer("Booked [2]. Invented [9]. Both [1, 9].", 3), "Booked [2]. Invented. Both [1].");
        assert_eq!(clean_answer("Keep [brackets] like this [1]", 2), "Keep [brackets] like this [1]");
    }
}

//! Email drafting from a meeting's minutes (no chat, copy only, never sent).
//!
//! Privacy rule: the model only ever sees the points the teacher ticked (or, for the edit tools,
//! the current draft) — never the transcript. Greeting and sign-off are added here in code, not by
//! the model. Prompts are short and explicit for a 2B model (Gemma 4 E2B).

use serde::{Deserialize, Serialize};

/// A point from the minutes the teacher can tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub id: usize,
    /// The heading it was under ("Action items", "Decisions", …), or "" if none.
    pub section: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Audience {
    Parent,
    Colleague,
    Leadership,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tool {
    Shorten,
    Formal,
    Clarity,
}

/// Splits the minutes (the small Markdown subset the model writes) into tickable points.
/// Bullets and numbered items become points; plain paragraphs too. "Not discussed." is skipped.
pub fn points(markdown: &str) -> Vec<Point> {
    let mut out = Vec::new();
    let mut section = String::new();
    for raw in markdown.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(h) = line.strip_prefix('#') {
            section = clean_inline(h.trim_start_matches('#').trim());
            continue;
        }
        let text = strip_list_marker(line);
        let text = clean_inline(text);
        if text.is_empty() || is_nothing(&text) {
            continue;
        }
        out.push(Point { id: out.len(), section: section.clone(), text });
    }
    out
}

fn strip_list_marker(line: &str) -> &str {
    for m in ["- ", "* ", "• ", "+ "] {
        if let Some(t) = line.strip_prefix(m) {
            return t.trim();
        }
    }
    // "1. text" / "2) text"
    let digits = line.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits < 4 {
        let rest = &line[digits..];
        if let Some(t) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return t.trim();
        }
    }
    line
}

fn clean_inline(s: &str) -> String {
    s.replace("**", "").replace("__", "").trim().to_string()
}

fn is_nothing(t: &str) -> bool {
    let t = t.trim_end_matches('.').to_lowercase();
    matches!(t.as_str(), "not discussed" | "none" | "n/a" | "nothing to report")
}

const BODY_RULES: &str = "Use ONLY the notes. Do not add facts, names, dates, numbers or promises that are not in the notes. \
If the notes do not support a sentence, leave it out. No greeting, no sign-off, no subject line, no markdown, \
no introduction. Use Australian English. Reply with the email body only.";

fn audience_line(a: Audience, child: Option<&str>) -> String {
    match a {
        Audience::Parent => {
            let c = child.map(str::trim).filter(|c| !c.is_empty()).unwrap_or("the child");
            format!(
                "The reader is the parent or carer of {c}. Write warmly in plain English and say what happens next. \
The only person you may name is {c}. Never name any other child or adult."
            )
        }
        Audience::Colleague => "The reader is a teaching colleague. Be professional and brief.".to_string(),
        Audience::Leadership => {
            "The reader is the school leadership team. Be concise: what was decided and what happens next.".to_string()
        }
    }
}

/// Prompt for a first draft from the ticked points.
pub fn draft_prompt(points: &[&str], audience: Audience, child: Option<&str>) -> String {
    let notes: String = points.iter().map(|p| format!("- {}\n", one_line(p))).collect();
    format!(
        "You write the body of an email from a teacher's meeting notes.\n{}\n{BODY_RULES}\nWrite 3 to 6 short sentences.\nNOTES:\n<<<\n{notes}>>>",
        audience_line(audience, child)
    )
}

/// Prompt for an edit tool. The model sees only the current body.
pub fn tool_prompt(tool: Tool, body: &str) -> String {
    let words = body.split_whitespace().count();
    let task = match tool {
        // A 2B model ignores "a third shorter"; an explicit word limit works.
        Tool::Shorten => format!(
            "Rewrite the email body in at most {} words. Merge sentences and drop filler words. Keep the key facts and every name exactly as written.",
            (words * 3 / 5).max(12)
        ),
        Tool::Formal => "Rewrite the email body in a more formal, polite register. Replace contractions. Keep every fact and every name exactly as written.".to_string(),
        Tool::Clarity => "Fix only grammar, punctuation and unclear sentences. Do not change the meaning, the names or the length much.".to_string(),
    };
    format!(
        "{task}\nAdd nothing new: no new facts, names, dates or numbers. No greeting, no sign-off, no markdown, no introduction. \
Reply with the rewritten body only.\nBODY:\n<<<\n{}\n>>>",
        body.trim()
    )
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn greeting(a: Audience) -> &'static str {
    match a {
        Audience::Parent => "Dear Parent/Carer,",
        Audience::Colleague => "Hi,",
        Audience::Leadership => "Dear Leadership Team,",
    }
}

pub const SIGN_OFF: &str = "Kind regards,\n[Your name]";

fn is_greeting(line: &str) -> bool {
    let l = line.trim().to_lowercase();
    ["dear ", "hi ", "hi,", "hello", "good morning", "good afternoon", "to whom"].iter().any(|g| l.starts_with(g)) && l.len() < 60
}

fn is_sign_off(line: &str) -> bool {
    let l = line.trim().trim_end_matches([',', '.', '!']).to_lowercase();
    const PHRASES: [&str; 13] = [
        "kind regards", "regards", "warm regards", "best regards", "best wishes", "best", "thanks", "thank you",
        "many thanks", "sincerely", "yours sincerely", "yours faithfully", "cheers",
    ];
    // "Kind regards" alone, or "Kind regards, Ms Lee" on one line: at most three words after the
    // comma, each capitalised (a name), so "Thanks, the team did well" stays in the body.
    let original = line.trim().trim_end_matches([',', '.', '!']);
    PHRASES.iter().any(|p| {
        if l == *p {
            return true;
        }
        if !l.starts_with(&format!("{p},")) {
            return false;
        }
        let rest: Vec<&str> = original[p.len() + 1..].split_whitespace().collect();
        !rest.is_empty() && rest.len() <= 3 && rest.iter().all(|w| w.chars().next().is_some_and(char::is_uppercase))
    })
}

/// Cleans what the model wrote down to the plain body: drops "Here is…" preambles, code fences,
/// Subject lines, any greeting or sign-off it added anyway, quotes around everything, and
/// Markdown emphasis/headings.
pub fn clean_body(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.lines() {
        let t = raw.trim();
        let low = t.to_lowercase();
        if t.starts_with("```") || low.starts_with("subject:") || low.starts_with("body:") {
            continue;
        }
        if lines.is_empty() && (low.starts_with("here is") || low.starts_with("here's") || low.starts_with("sure") || low.starts_with("certainly")) {
            continue;
        }
        if t == "<<<" || t == ">>>" {
            continue;
        }
        let t = t.trim_start_matches('#').trim();
        let t = t.replace("**", "").replace("__", "");
        let t = match t.strip_prefix("* ") {
            Some(rest) => format!("- {rest}"),
            None => t,
        };
        lines.push(t);
    }
    // Greeting at the top, sign-off (and whatever follows it, e.g. a name) at the bottom.
    while lines.first().is_some_and(|l| l.is_empty() || is_greeting(l)) {
        lines.remove(0);
    }
    if let Some(i) = lines.iter().position(|l| is_sign_off(l)) {
        lines.truncate(i);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    let mut body = lines.join("\n");
    // Collapse runs of blank lines.
    while body.contains("\n\n\n") {
        body = body.replace("\n\n\n", "\n\n");
    }
    let body = body.trim();
    let body = body.strip_prefix('"').and_then(|b| b.strip_suffix('"')).unwrap_or(body);
    body.trim().to_string()
}

/// Greeting + body + sign-off.
pub fn assemble(greeting: &str, body: &str, sign_off: &str) -> String {
    let mut s = String::new();
    if !greeting.trim().is_empty() {
        s.push_str(greeting.trim());
        s.push_str("\n\n");
    }
    s.push_str(body.trim());
    if !sign_off.trim().is_empty() {
        s.push_str("\n\n");
        s.push_str(sign_off.trim());
    }
    s
}

/// Splits an edited email back into (greeting, body, sign-off) so the edit tools only send the
/// body to the model and keep the teacher's own greeting and sign-off untouched.
pub fn split(email: &str) -> (String, String, String) {
    let lines: Vec<&str> = email.lines().collect();
    let mut start = 0;
    while start < lines.len() && lines[start].trim().is_empty() {
        start += 1;
    }
    let greeting = if start < lines.len() && is_greeting(lines[start]) {
        start += 1;
        lines[start - 1].trim().to_string()
    } else {
        String::new()
    };
    let end = lines[start..].iter().rposition(|l| is_sign_off(l)).map(|i| i + start).unwrap_or(lines.len());
    let body = lines[start..end].join("\n").trim().to_string();
    let sign_off = lines[end..].join("\n").trim().to_string();
    (greeting, body, sign_off)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTES: &str = "## Overview\nWe met about **Mia's** reading.\n\n## Decisions\n- Mia moves to the green group\n* Weekly reading log\n\n## Action items\n1. Ms Lee to send the log by Friday\n2) Parents read 15 min a night\n\n## Follow-ups\nNot discussed.";

    #[test]
    fn points_from_minutes() {
        let p = points(MINUTES);
        let texts: Vec<&str> = p.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(
            texts,
            vec![
                "We met about Mia's reading.",
                "Mia moves to the green group",
                "Weekly reading log",
                "Ms Lee to send the log by Friday",
                "Parents read 15 min a night"
            ]
        );
        assert_eq!(p[3].section, "Action items");
        assert_eq!(p[0].section, "Overview");
        assert!(p.iter().enumerate().all(|(i, x)| x.id == i));
    }

    #[test]
    fn prompt_contains_only_ticked_points() {
        let pr = draft_prompt(&["Mia moves to the green group"], Audience::Parent, Some("Mia"));
        assert!(pr.contains("- Mia moves to the green group"));
        assert!(pr.contains("The only person you may name is Mia"));
        assert!(!pr.contains("Ms Lee"));
        let pr = draft_prompt(&["a\nb"], Audience::Leadership, None);
        assert!(pr.contains("- a b\n"), "points are single lines");
    }

    #[test]
    fn cleans_model_output() {
        let raw = "Here is the email body:\n```\nDear Parent/Carer,\n\n**Mia** is moving to the green reading group.\n# We will send a log.\n\nKind regards,\nMs Lee\n```";
        assert_eq!(clean_body(raw), "Mia is moving to the green reading group.\nWe will send a log.");
        assert_eq!(clean_body("\"Just this.\""), "Just this.");
        assert_eq!(clean_body("Subject: Reading\nHi all,\nText here.\nThanks,\nBob"), "Text here.");
        assert_eq!(clean_body("Text here.\nKind regards, Liam"), "Text here.");
        assert_eq!(clean_body("Text here.\nKind regards, Ms Lee"), "Text here.");
        assert_eq!(clean_body("Text here.\nThanks, the team did well this term."), "Text here.\nThanks, the team did well this term.");
        assert_eq!(clean_body("Thanks to everyone who came, it went well.\nMore."), "Thanks to everyone who came, it went well.\nMore.");
    }

    #[test]
    fn split_and_assemble_round_trip() {
        let e = assemble(greeting(Audience::Parent), "Line one.\n\nLine two.", SIGN_OFF);
        let (g, b, s) = split(&e);
        assert_eq!(g, "Dear Parent/Carer,");
        assert_eq!(b, "Line one.\n\nLine two.");
        assert_eq!(s, SIGN_OFF);
        let (g, b, s) = split("No greeting here.\nMore.");
        assert_eq!((g.as_str(), b.as_str(), s.as_str()), ("", "No greeting here.\nMore.", ""));
    }
}

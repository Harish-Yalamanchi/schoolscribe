//! Email drafting from a meeting's minutes (no chat, copy only, never sent).
//!
//! Privacy rule: the model only ever sees the points the teacher ticked (or, for the edit tools,
//! the current draft) — never the transcript. Greeting and sign-off are added here in code, not by
//! the model. Prompts are short and explicit for a small model (Gemma 4 E4B).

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
        let text = crate::sections::strip_stamp(strip_list_marker(line));
        let text = clean_inline(text);
        // Topic names under "Also discussed" aren't facts to write about.
        if text.is_empty() || is_nothing(&text) || crate::languages::english_heading(&section) == crate::sections::ALSO_HEADING {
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
    matches!(t.as_str(), "not discussed" | "none" | "none recorded" | "n/a" | "nothing to report")
        || t.starts_with("none found. check the transcript")
        || t.starts_with("no clear topics were found")
        || t.starts_with("no other points were found")
}

const BODY_RULES: &str = "Use ONLY the notes. Do not add facts, names, dates, numbers or promises that are not in the notes. \
If the notes do not support a line, leave it out. No greeting, no sign-off, no subject line, no headings, no bold, \
no introduction. Use Australian English.";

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
    let notes: String = points.iter().map(|p| format!("- {}\n", one_line(crate::sections::strip_check(p)))).collect();
    format!(
        "You turn a teacher's meeting notes into the list part of an email.\n{}\n{BODY_RULES}\n\
Write one short, clear bullet line for each note, starting with \"- \". Reply with the bullet lines only.\nNOTES:\n<<<\n{notes}>>>",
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

/// Prompt for the summary's edit tools (Shorten / More formal / Fix clarity). The model sees only
/// the minutes, never the transcript, and must keep the "## " headings.
pub fn summary_tool_prompt(tool: Tool, markdown: &str) -> String {
    let words = markdown.split_whitespace().count();
    let task = match tool {
        Tool::Shorten => format!("Rewrite these meeting minutes in at most {} words. Merge and trim bullet points.", (words * 3 / 5).max(30)),
        Tool::Formal => "Rewrite these meeting minutes in a more formal register.".to_string(),
        Tool::Clarity => "Fix grammar, punctuation and unclear wording in these meeting minutes. Do not change the meaning.".to_string(),
    };
    format!(
        "{task}\nKeep every heading line that starts with \"## \" exactly as it is, in the same order. Keep bullet points \
starting with \"- \". Keep every name, date and number exactly as written, and keep times like [12:34] and notes like \
(please check: Friday) at the end of their bullet. Add nothing new. No introduction. \
Reply with the minutes only.\nMINUTES:\n<<<\n{}\n>>>",
        markdown.trim()
    )
}

/// The model's rewrite of the minutes, or None if it lost the layout (a heading went missing).
pub fn check_summary_rewrite(before: &str, after: &str) -> Option<String> {
    let after = after.trim().trim_start_matches("```markdown").trim_start_matches("```").trim_end_matches("```").trim();
    let after: String = after.lines().filter(|l| l.trim() != "<<<" && l.trim() != ">>>").collect::<Vec<_>>().join("\n");
    let headings = |s: &str| s.lines().filter(|l| l.trim_start().starts_with('#')).map(|l| l.trim().trim_start_matches('#').trim().to_lowercase()).collect::<Vec<_>>();
    let (hb, ha) = (headings(before), headings(&after));
    if after.trim().is_empty() || hb.iter().any(|h| !ha.contains(h)) {
        return None;
    }
    Some(after.trim().to_string())
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The line before the list (added in code, not by the model).
pub fn intro(a: Audience, child: Option<&str>) -> String {
    match (a, child.map(str::trim).filter(|c| !c.is_empty())) {
        (Audience::Parent, Some(c)) => format!("Here are the things we discussed about {c}:"),
        _ => "Here are the things we discussed:".to_string(),
    }
}

/// The line after the list.
pub const CLOSING: &str = "Please let me know if you have any questions.";

/// Intro + the model's bullet lines + closing line.
pub fn discussed_body(a: Audience, child: Option<&str>, bullets: &str) -> String {
    format!("{}\n\n{}\n\n{CLOSING}", intro(a, child), bullets.trim())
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
    fn times_and_check_notes_stay_out_of_emails() {
        let md = "## Key points\n- **Bus** — It leaves on Friday. (please check: Friday) [12:34]\n\n## Possible tasks and decisions (please confirm)\nNone found. Check the transcript if you expected some.";
        let p = points(md);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].text, "Bus — It leaves on Friday. (please check: Friday)", "still visible when ticking");
        assert!(draft_prompt(&[&p[0].text], Audience::Colleague, None).contains("- Bus — It leaves on Friday.\n"));
    }

    #[test]
    fn prompt_contains_only_ticked_points() {
        let pr = draft_prompt(&["Mia moves to the green group"], Audience::Parent, Some("Mia"));
        assert!(pr.contains("- Mia moves to the green group"));
        assert!(pr.contains("The only person you may name is Mia"));
        assert!(pr.contains("bullet line for each note"));
        let body = discussed_body(Audience::Parent, Some("Mia"), "- One\n- Two\n");
        assert_eq!(body, "Here are the things we discussed about Mia:\n\n- One\n- Two\n\nPlease let me know if you have any questions.");
        assert!(discussed_body(Audience::Colleague, None, "- x").starts_with("Here are the things we discussed:\n"));
        let (g, b, s) = split(&assemble(greeting(Audience::Parent), &body, SIGN_OFF));
        assert_eq!((g.as_str(), b.as_str(), s.as_str()), ("Dear Parent/Carer,", body.as_str(), SIGN_OFF));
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
    fn summary_rewrite_must_keep_the_headings() {
        let before = "## Overview\nA.\n\n## Decisions\n- B";
        assert!(summary_tool_prompt(Tool::Clarity, before).contains("MINUTES:\n<<<\n## Overview"));
        assert_eq!(check_summary_rewrite(before, "```markdown\n## Overview\nA!\n## Decisions\n- B\n```").as_deref(), Some("## Overview\nA!\n## Decisions\n- B"));
        assert_eq!(check_summary_rewrite(before, "## Overview\nOnly one section"), None);
        assert_eq!(check_summary_rewrite(before, "  "), None);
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

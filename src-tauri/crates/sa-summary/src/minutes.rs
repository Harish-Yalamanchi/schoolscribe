//! The parts of writing minutes that don't need the model, so they can be unit-tested:
//!
//! - **Tagged chunk notes.** For long meetings each part of the transcript becomes short notes whose
//!   bullets carry a tag: `[agreed]`, `[suggested]`, `[action: who]` (or `[action: unassigned]`) or
//!   `[question]`. The final pass gets them grouped, so only agreed facts can become decisions,
//!   questions go to follow-ups, and untagged facts are key points only. An owner the source never
//!   mentions is treated as unassigned, so an owner can't be invented. Tags never reach the
//!   saved minutes.
//! - **Section order.** The model writes Decisions and Action items first (if it is cut short, the
//!   least important part is lost); the minutes are then put back in the template's order.
//! - **Cut short.** If the model hit its output limit, one retry with tighter wording; if it is
//!   still cut, the minutes are saved with a visible notice instead of looking complete.

use crate::templates::Template;

/// Added to the end of minutes the model couldn't finish.
pub const CUT_SHORT_NOTICE: &str = "> **This summary was cut short.** The model ran out of room, so the end may \
be missing. Check it against the transcript, or rewrite the summary.";

/// Sections the model writes first.
const FIRST: &[&str] = &["Decisions", "Motions and decisions", "Action items"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tag {
    Agreed,
    Suggested,
    /// The owner, or None when no owner was given (never guessed).
    Action(Option<String>),
    Question,
    /// No tag: a plain fact (Key points only).
    Fact,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub tag: Tag,
    pub text: String,
}

/// The tag inside `[...]` (without the brackets), if it is one of ours.
fn tag_of(inner: &str) -> Option<Tag> {
    let t = inner.trim().to_lowercase();
    match t.as_str() {
        "agreed" | "decision" | "decided" => return Some(Tag::Agreed),
        "suggested" | "suggestion" | "idea" => return Some(Tag::Suggested),
        "question" | "open question" => return Some(Tag::Question),
        _ => {}
    }
    let rest = t.strip_prefix("action")?;
    if !(rest.is_empty() || rest.starts_with(':') || rest.starts_with(' ')) {
        return None;
    }
    // Keep the owner's own spelling from the original text.
    let who = inner.trim()["action".len()..].trim_start_matches([':', ' ']).trim();
    let unassigned = ["", "unassigned", "none", "unknown", "nobody", "owner not confirmed", "not confirmed", "?"];
    Some(Tag::Action(if unassigned.contains(&who.to_lowercase().as_str()) { None } else { Some(who.to_string()) }))
}

/// Removes our tags (`[agreed]`, `[action: Ms Lee]`, …) anywhere in `text`. Other brackets stay.
pub fn strip_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        match after.find(']') {
            Some(close) if close <= 80 && tag_of(&after[..close]).is_some() => {
                out.push_str(&rest[..open]);
                rest = after[close + 1..].strip_prefix(' ').unwrap_or(&after[close + 1..]);
            }
            _ => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    // A bullet whose tag was stripped can be left as "-  text"; tidy the double space.
    out.lines()
        .map(|l| match l.strip_prefix("-  ") {
            Some(rest) => format!("- {}", rest.trim_start()),
            None => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Parses the model's notes for one part of the meeting. `source` is the text those notes were
/// written from: an action owner that doesn't appear in it is treated as unassigned.
pub fn parse_notes(raw: &str, source: &str) -> Vec<Note> {
    let source_lower = source.to_lowercase();
    raw.lines()
        .filter_map(|line| {
            let mut l = line.trim();
            l = l.trim_start_matches(['-', '*', '•']).trim_start();
            if let Some((n, rest)) = l.split_once(". ") {
                if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
                    l = rest;
                }
            }
            let (tag, text) = match l.strip_prefix('[').and_then(|a| a.split_once(']')) {
                Some((inner, text)) => match tag_of(inner) {
                    Some(tag) => (tag, text.trim()),
                    None => (Tag::Fact, l),
                },
                None => (Tag::Fact, l),
            };
            let text = strip_tags(text).trim().to_string();
            if text.is_empty() {
                return None;
            }
            let tag = match tag {
                Tag::Action(Some(who)) if !source_lower.contains(&who.to_lowercase()) => Tag::Action(None),
                t => t,
            };
            Some(Note { tag, text })
        })
        .collect()
}

/// Notes written back as tagged bullets (for condensing them again).
pub fn tagged_text(notes: &[Note]) -> String {
    notes
        .iter()
        .map(|n| match &n.tag {
            Tag::Agreed => format!("- [agreed] {}", n.text),
            Tag::Suggested => format!("- [suggested] {}", n.text),
            Tag::Action(Some(w)) => format!("- [action: {w}] {}", n.text),
            Tag::Action(None) => format!("- [action: unassigned] {}", n.text),
            Tag::Question => format!("- [question] {}", n.text),
            Tag::Fact => format!("- {}", n.text),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The notes grouped for the final pass, without tags: each group says where it may go.
pub fn routed(notes: &[Note]) -> String {
    let pick = |f: &dyn Fn(&Tag) -> bool| notes.iter().filter(|n| f(&n.tag)).collect::<Vec<_>>();
    let groups: [(&str, Vec<&Note>); 5] = [
        ("Agreed or confirmed (the only facts that may go in Decisions)", pick(&|t| *t == Tag::Agreed)),
        ("Tasks (for Action items)", pick(&|t| matches!(t, Tag::Action(_)))),
        ("Suggestions and ideas (not decisions)", pick(&|t| *t == Tag::Suggested)),
        ("Open questions (for follow-ups or open questions; not decisions)", pick(&|t| *t == Tag::Question)),
        ("Other facts (key points only; never decisions)", pick(&|t| *t == Tag::Fact)),
    ];
    let mut out = String::new();
    for (label, items) in groups {
        if items.is_empty() {
            continue;
        }
        out.push_str(label);
        out.push_str(":\n");
        for n in items {
            match &n.tag {
                Tag::Action(Some(w)) => out.push_str(&format!("- **{w}** — {}\n", n.text)),
                Tag::Action(None) => out.push_str(&format!("- owner not confirmed — {}\n", n.text)),
                _ => out.push_str(&format!("- {}\n", n.text)),
            }
        }
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// The template's sections in the order the model should write them: Decisions and Action items
/// first, then the rest in the template's order.
pub fn writing_order(template: &Template) -> Vec<(&'static str, &'static str)> {
    let first = template.sections.iter().filter(|(h, _)| FIRST.contains(h));
    let rest = template.sections.iter().filter(|(h, _)| !FIRST.contains(h));
    first.chain(rest).copied().collect()
}

fn same_heading(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.trim().trim_matches(|c: char| c == '*' || c == ':' || c == '#' || c.is_whitespace()).to_lowercase();
    norm(a) == norm(b)
}

/// Puts the minutes back into the template's order. Sections the template doesn't know stay, after
/// the known ones; a one-line title before the first heading, or an empty unknown heading, is dropped.
/// Minutes with no headings at all are returned as written.
pub fn display_order(markdown: &str, template: &Template) -> String {
    let mut preamble: Vec<&str> = Vec::new();
    let mut sections: Vec<(String, Vec<&str>)> = Vec::new();
    for line in markdown.lines() {
        if let Some(h) = line.trim_start().strip_prefix("## ") {
            sections.push((h.trim().to_string(), Vec::new()));
        } else if let Some((_, body)) = sections.last_mut() {
            body.push(line);
        } else {
            preamble.push(line);
        }
    }
    if sections.is_empty() {
        return markdown.trim().to_string();
    }
    let render = |(h, body): &(String, Vec<&str>)| format!("## {h}\n{}", body.join("\n").trim()).trim().to_string();
    let mut used = vec![false; sections.len()];
    let mut parts: Vec<String> = Vec::new();
    let pre: Vec<&str> = preamble.iter().copied().filter(|l| !l.trim().is_empty()).collect();
    if pre.len() > 1 {
        parts.push(pre.join("\n"));
    }
    for (heading, _) in template.sections {
        if let Some(i) = (0..sections.len()).find(|&i| !used[i] && same_heading(&sections[i].0, heading)) {
            used[i] = true;
            parts.push(render(&sections[i]));
        }
    }
    for (i, s) in sections.iter().enumerate() {
        // An unknown heading with nothing under it is a title the model added ("## Staff meeting").
        if !used[i] && s.1.iter().any(|l| !l.trim().is_empty()) {
            parts.push(render(s));
        }
    }
    parts.join("\n\n")
}

/// Runs `generate(tight)` (which returns the text and whether it hit the output limit); if cut
/// short, once more with tighter wording. Returns the last text and whether it is still cut.
pub fn write_with_retry<E>(mut generate: impl FnMut(bool) -> Result<(String, bool), E>) -> Result<(String, bool), E> {
    let (text, cut) = generate(false)?;
    if !cut {
        return Ok((text, false));
    }
    generate(true)
}

/// The minutes as saved: tags removed, template order, and the notice if they were cut short.
pub fn finish(raw: &str, cut_short: bool, template: &Template) -> String {
    let md = display_order(&strip_tags(raw), template);
    if cut_short { format!("{md}\n\n{CUT_SHORT_NOTICE}") } else { md }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates;

    #[test]
    fn notes_are_parsed_with_tags_and_owners_are_never_invented() {
        let source = "You: Ms Lee, can you book the bus? Speaker 2: Yes. Speaker 3: Maybe a disco?";
        let raw = "- [agreed] Bus for Friday is going ahead\n\
                   * [action: Ms Lee] Book the bus by Wednesday\n\
                   - [action: Mr Brown] Email parents\n\
                   - [Action] Order shirts\n\
                   - [action: unassigned] Find a venue\n\
                   1. [suggested] A school disco\n\
                   - [question] Who pays for the CRT?\n\
                   - Reports are due on the 28th\n\
                   - [inaudible] part stays as a fact\n\
                   \n- [agreed]   ";
        let n = parse_notes(raw, source);
        assert_eq!(
            n,
            vec![
                Note { tag: Tag::Agreed, text: "Bus for Friday is going ahead".into() },
                Note { tag: Tag::Action(Some("Ms Lee".into())), text: "Book the bus by Wednesday".into() },
                // Mr Brown is never mentioned in the source, so he can't be the owner.
                Note { tag: Tag::Action(None), text: "Email parents".into() },
                Note { tag: Tag::Action(None), text: "Order shirts".into() },
                Note { tag: Tag::Action(None), text: "Find a venue".into() },
                Note { tag: Tag::Suggested, text: "A school disco".into() },
                Note { tag: Tag::Question, text: "Who pays for the CRT?".into() },
                Note { tag: Tag::Fact, text: "Reports are due on the 28th".into() },
                Note { tag: Tag::Fact, text: "[inaudible] part stays as a fact".into() },
            ]
        );
        // Round trip for condensing.
        assert_eq!(parse_notes(&tagged_text(&n), source), n);
    }

    #[test]
    fn routing_keeps_only_agreed_facts_for_decisions() {
        let n = parse_notes(
            "- [question] Who pays?\n- Reports due 28th\n- [suggested] Disco\n- [action: You] Book bus\n- [action: unassigned] Find venue\n- [agreed] Carnival is on the 21st",
            "You: hello",
        );
        let r = routed(&n);
        let section = |label: &str| {
            let start = r.find(label).unwrap_or_else(|| panic!("{label} missing in {r}"));
            let end = r[start..].find("\n\n").map_or(r.len(), |e| start + e);
            r[start..end].to_string()
        };
        assert!(section("Agreed or confirmed").contains("Carnival is on the 21st"));
        assert!(!section("Agreed or confirmed").contains("Reports") && !section("Agreed or confirmed").contains("Disco"));
        assert!(section("Tasks").contains("**You** — Book bus") && section("Tasks").contains("owner not confirmed — Find venue"));
        assert!(section("Open questions").contains("Who pays?"));
        assert!(section("Other facts").contains("Reports due 28th"));
        assert!(section("Suggestions").contains("Disco"));
        assert!(!r.contains('['), "no tags reach the final pass: {r}");
        assert_eq!(routed(&[]), "");
    }

    #[test]
    fn tags_are_stripped_but_other_brackets_stay() {
        assert_eq!(strip_tags("- [agreed] Bus on Friday"), "- Bus on Friday");
        assert_eq!(strip_tags("- [Action: Ms Lee] Book it [question] ok"), "- Book it ok");
        assert_eq!(strip_tags("- Mia [Year 4] reads [inaudible]"), "- Mia [Year 4] reads [inaudible]");
        assert_eq!(strip_tags("[actionable] stays"), "[actionable] stays");
        assert_eq!(strip_tags("unclosed [agreed"), "unclosed [agreed");
    }

    #[test]
    fn decisions_and_actions_are_written_first_then_shown_in_template_order() {
        let staff = templates::by_id(Some("staff"));
        let order: Vec<&str> = writing_order(staff).iter().map(|s| s.0).collect();
        assert_eq!(order, ["Decisions", "Action items", "Overview", "Key points", "Follow-ups and open questions"]);
        let pt = templates::by_id(Some("parent-teacher"));
        assert_eq!(writing_order(pt)[0].0, "Action items");
        assert_eq!(writing_order(pt).len(), pt.sections.len());

        let written = "## Staff meeting\n\n## Decisions\n- [agreed] Bus Friday\n\n## Action items\n- **You** — book\n\n## Overview\nWe met.\n\n## Key points\n- **Bus** — Friday";
        assert_eq!(
            finish(written, false, staff),
            "## Overview\nWe met.\n\n## Key points\n- **Bus** — Friday\n\n## Decisions\n- Bus Friday\n\n## Action items\n- **You** — book"
        );
    }

    #[test]
    fn unexpected_text_is_kept_not_dropped() {
        let staff = templates::by_id(Some("staff"));
        // A heading the template doesn't have stays (after the known ones).
        assert_eq!(display_order("## Decisions\n- A\n## Extras\n- B\n## Overview\nO", staff), "## Overview\nO\n\n## Decisions\n- A\n\n## Extras\n- B");
        // No headings at all: shown as written.
        assert_eq!(display_order("Just some text\n- and a bullet", staff), "Just some text\n- and a bullet");
        // More than a title before the first heading: kept.
        assert_eq!(display_order("Line one\nLine two\n## Overview\nO", staff), "Line one\nLine two\n\n## Overview\nO");
        assert_eq!(display_order("**Minutes**\n## Overview\nO", staff), "## Overview\nO");
    }

    #[test]
    fn cut_short_minutes_get_one_retry_then_a_notice() {
        let staff = templates::by_id(Some("staff"));
        // Finished first time: no retry.
        let mut calls = Vec::new();
        let r: Result<_, ()> = write_with_retry(|tight| {
            calls.push(tight);
            Ok(("## Overview\nDone".to_string(), false))
        });
        assert_eq!(r.unwrap(), ("## Overview\nDone".to_string(), false));
        assert_eq!(calls, [false]);
        // Cut, then fine with tighter wording.
        let mut calls = Vec::new();
        let r: Result<_, ()> = write_with_retry(|tight| {
            calls.push(tight);
            Ok((if tight { "short" } else { "long…" }.to_string(), !tight))
        });
        assert_eq!(r.unwrap(), ("short".to_string(), false));
        assert_eq!(calls, [false, true]);
        // Cut twice: kept, and marked.
        let r: Result<_, ()> = write_with_retry(|_| Ok(("## Overview\nPart".to_string(), true)));
        let (text, cut) = r.unwrap();
        assert!(cut);
        let saved = finish(&text, cut, staff);
        assert!(saved.ends_with(CUT_SHORT_NOTICE) && saved.starts_with("## Overview\nPart"));
        assert!(!finish("## Overview\nAll", false, staff).contains("cut short"));
        // Errors pass straight through.
        let r: Result<(String, bool), &str> = write_with_retry(|_| Err("cancelled"));
        assert_eq!(r, Err("cancelled"));
    }
}

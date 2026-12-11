//! Minutes in another language. The model translates the finished minutes, never the transcript, so
//! the checks that kept them true still hold. It keeps the English headings; they are swapped for the
//! ones below afterwards, so the app still knows which section is which.

use crate::sections::{ACTIONS_HEADING, ALSO_HEADING, DECISIONS_HEADING, NOTES_HEADING, OVERVIEW_HEADING, QUESTIONS_HEADING};

/// (id, name shown, the language's own name).
pub const LANGUAGES: &[(&str, &str, &str)] = &[
    ("fr", "French", "Français"),
    ("it", "Italian", "Italiano"),
    ("es", "Spanish", "Español"),
    ("de", "German", "Deutsch"),
    ("el", "Greek", "Ελληνικά"),
    ("vi", "Vietnamese", "Tiếng Việt"),
    ("zh", "Chinese (Simplified)", "简体中文"),
    ("ar", "Arabic", "العربية"),
];

/// Every heading the minutes can have, in English, then in the order of `LANGUAGES`.
const HEADINGS: &[[&str; 9]] = &[
    [OVERVIEW_HEADING, "Vue d'ensemble", "Panoramica", "Resumen", "Überblick", "Επισκόπηση", "Tổng quan", "概述", "نظرة عامة"],
    ["Key points", "Points clés", "Punti chiave", "Puntos clave", "Wichtigste Punkte", "Βασικά σημεία", "Điểm chính", "要点", "النقاط الرئيسية"],
    ["What was discussed", "Ce qui a été abordé", "Argomenti trattati", "Lo que se habló", "Besprochene Themen", "Τι συζητήθηκε", "Những gì đã thảo luận", "讨论内容", "ما تمت مناقشته"],
    ["Situation and supports", "Situation et soutiens", "Situazione e supporti", "Situación y apoyos", "Situation und Unterstützung", "Κατάσταση και υποστήριξη", "Tình hình và hỗ trợ", "情况与支持", "الوضع والدعم"],
    ["Key dates", "Dates clés", "Date importanti", "Fechas clave", "Wichtige Termine", "Σημαντικές ημερομηνίες", "Các mốc thời gian", "重要日期", "تواريخ مهمة"],
    [
        "Goals and supports reviewed",
        "Objectifs et soutiens examinés",
        "Obiettivi e supporti esaminati",
        "Objetivos y apoyos revisados",
        "Überprüfte Ziele und Unterstützung",
        "Στόχοι και υποστήριξη που εξετάστηκαν",
        "Mục tiêu và hỗ trợ đã xem xét",
        "已审查的目标与支持",
        "الأهداف والدعم الذي تمت مراجعته",
    ],
    ["Curriculum and planning", "Programme et planification", "Programma e pianificazione", "Currículo y planificación", "Lehrplan und Planung", "Πρόγραμμα σπουδών και σχεδιασμός", "Chương trình học và kế hoạch", "课程与规划", "المنهج والتخطيط"],
    ["Items discussed", "Points abordés", "Punti discussi", "Puntos tratados", "Besprochene Punkte", "Θέματα που συζητήθηκαν", "Các mục đã thảo luận", "讨论事项", "البنود التي نوقشت"],
    ["Evidence and strategies", "Données et stratégies", "Evidenze e strategie", "Evidencias y estrategias", "Erkenntnisse und Strategien", "Στοιχεία και στρατηγικές", "Bằng chứng và chiến lược", "证据与策略", "الأدلة والاستراتيجيات"],
    ["Business discussed", "Affaires traitées", "Questioni trattate", "Asuntos tratados", "Behandelte Angelegenheiten", "Εργασίες της συνεδρίασης", "Các vấn đề đã bàn", "议程事项", "الأعمال التي نوقشت"],
    [DECISIONS_HEADING, "Décisions", "Decisioni", "Decisiones", "Beschlüsse", "Αποφάσεις", "Quyết định", "决定", "القرارات"],
    [ACTIONS_HEADING, "Actions à mener", "Azioni da svolgere", "Tareas pendientes", "Aufgaben", "Ενέργειες", "Việc cần làm", "待办事项", "المهام"],
    [QUESTIONS_HEADING, "Questions en suspens", "Domande aperte", "Preguntas abiertas", "Offene Fragen", "Ανοιχτά ερωτήματα", "Câu hỏi còn mở", "未决问题", "أسئلة مفتوحة"],
    [ALSO_HEADING, "Également abordé", "Discusso anche", "También se habló de", "Außerdem besprochen", "Συζητήθηκαν επίσης", "Cũng đã thảo luận", "其他讨论", "نوقش أيضًا"],
    [NOTES_HEADING, "Vos notes", "Dalle tue note", "De tus notas", "Aus Ihren Notizen", "Από τις σημειώσεις σας", "Từ ghi chú của bạn", "您的笔记", "من ملاحظاتك"],
];

/// Words code adds to the minutes, in English, then in the order of `LANGUAGES`. The model leaves them in English.
const PHRASES: &[[&str; 9]] = &[
    ["None recorded.", "Rien de noté.", "Nessuno registrato.", "Nada registrado.", "Nichts festgehalten.", "Δεν καταγράφηκε κάτι.", "Không có.", "无记录。", "لا شيء مسجل."],
    [
        "owner not confirmed",
        "responsable non confirmé",
        "responsabile non confermato",
        "responsable sin confirmar",
        "Zuständigkeit nicht bestätigt",
        "υπεύθυνος δεν επιβεβαιώθηκε",
        "chưa xác nhận người phụ trách",
        "负责人未确认",
        "المسؤول غير مؤكد",
    ],
];

/// `PHRASES` in any language put into language `i`.
fn local_phrases(text: &str, i: usize) -> String {
    let mut t = text.to_string();
    for row in PHRASES {
        for v in row {
            if *v != row[i] {
                t = t.replace(v, row[i]);
            }
        }
    }
    t
}

fn index(id: &str) -> Option<usize> {
    LANGUAGES.iter().position(|(i, _, _)| *i == id).map(|i| i + 1)
}

/// The English name of a heading in any of the languages ("Décisions" → "Decisions"); the heading itself
/// when it isn't one of ours.
pub fn english_heading(heading: &str) -> &str {
    HEADINGS.iter().find(|row| row.contains(&heading)).map_or(heading, |row| row[0])
}

/// The heading in language `id`, if it is one of ours.
fn heading_in(id: &str, english: &str) -> Option<&'static str> {
    let i = index(id)?;
    HEADINGS.iter().find(|row| row[0] == english).map(|row| row[i])
}

/// The minutes split into what is translated and the teacher's own notes, which stay as typed.
pub fn split_notes(markdown: &str) -> (String, String) {
    let mut at = markdown.len();
    let mut pos = 0;
    for line in markdown.split_inclusive('\n') {
        if line.trim().strip_prefix("## ").is_some_and(|h| english_heading(h.trim()) == NOTES_HEADING) {
            at = pos;
            break;
        }
        pos += line.len();
    }
    (markdown[..at].trim().to_string(), markdown[at..].trim().to_string())
}

/// The lines that are translated: every line that isn't a heading or empty, without its "- ".
fn texts(minutes: &str) -> Vec<&str> {
    minutes.lines().map(str::trim).filter(|l| !l.is_empty() && heading(l).is_none()).map(|l| l.strip_prefix("- ").unwrap_or(l)).collect()
}

/// Each line is numbered and translated on its own, and code puts the layout back. Given whole minutes, the
/// model left the topic names and everything after the key points in English.
pub fn translate_prompt(id: &str, minutes: &str) -> Option<String> {
    let (_, name, _) = LANGUAGES.iter().find(|(i, _, _)| *i == id)?;
    let list: Vec<String> = texts(minutes).iter().enumerate().map(|(i, t)| format!("{}. {t}", i + 1)).collect();
    Some(format!(
        "Translate each numbered line below into {name}. Reply with every number, in the same order, one line each, like \"1. ...\", and \
nothing else. Translate everything, also the topic names in **bold** (keep the ** marks), \"None recorded.\" and \"owner not confirmed\". \
Keep the names of people, places and programs, every number and date, text inside quotation marks, and notes like (please check: Friday), \
exactly as written. Add nothing and leave nothing out.\n\n{}",
        list.join("\n")
    ))
}

fn heading(line: &str) -> Option<&str> {
    line.trim().strip_prefix("## ").map(str::trim)
}

/// The translation in the layout of `minutes`, with the headings in that language and the teacher's notes put
/// back unchanged. None if a line is missing or most of them came back untranslated.
pub fn finish_translation(id: &str, minutes: &str, notes: &str, raw: &str) -> Option<String> {
    let source = texts(minutes);
    let mut got: Vec<Option<String>> = vec![None; source.len()];
    for line in raw.lines() {
        let line = line.trim();
        let Some((n, rest)) = line.split_once(['.', ')']) else { continue };
        let Ok(n) = n.trim().parse::<usize>() else { continue };
        let text = rest.trim();
        let text = text.strip_prefix("- ").unwrap_or(text).trim();
        if (1..=source.len()).contains(&n) && !text.is_empty() && got[n - 1].is_none() {
            got[n - 1] = Some(text.to_string());
        }
    }
    let got: Vec<String> = got.into_iter().collect::<Option<_>>()?;
    let same = got.iter().zip(&source).filter(|(a, b)| a.as_str() == **b).count();
    if same * 2 > source.len() {
        return None;
    }
    let local = |h: &str| heading_in(id, english_heading(h)).map_or_else(|| h.to_string(), str::to_string);
    let mut out: Vec<String> = Vec::new();
    let mut next = got.into_iter();
    for line in minutes.lines() {
        let l = line.trim();
        if l.is_empty() {
            out.push(String::new());
        } else if let Some(h) = heading(l) {
            out.push(format!("## {}", local(h)));
        } else {
            let text = next.next()?;
            let text = local_phrases(&text, index(id)?);
            out.push(if l.starts_with("- ") { format!("- {text}") } else { text });
        }
    }
    let notes: Vec<String> = notes.lines().map(|l| heading(l).map_or_else(|| l.to_string(), |h| format!("## {}", local(h)))).collect();
    Some([out.join("\n"), notes.join("\n")].into_iter().filter(|s| !s.trim().is_empty()).collect::<Vec<_>>().join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTES: &str = "## Overview\nStaff met about the camp.\n\n## Key points\n- **Camp:** It moved to March.\n\n## Decisions\nNone recorded.\n\n\
## Also discussed\n- Payment plans\n\n## From your notes\n- ring the bus company";

    #[test]
    fn headings_are_known_in_every_language_and_unique() {
        for row in HEADINGS {
            assert!(row.iter().all(|h| !h.is_empty()));
        }
        for i in 0..9 {
            let mut seen: Vec<&str> = HEADINGS.iter().map(|r| r[i]).collect();
            seen.sort();
            seen.dedup();
            assert_eq!(seen.len(), HEADINGS.len(), "column {i}");
        }
        for t in crate::templates::TEMPLATES {
            assert_eq!(english_heading(heading_in("fr", t.heading).unwrap()), t.heading);
        }
        assert!(!LANGUAGES.iter().any(|(_, n, _)| n.contains("Hindi")));
    }

    #[test]
    fn a_translation_keeps_the_layout_and_the_notes() {
        let (minutes, notes) = split_notes(MINUTES);
        assert!(minutes.ends_with("- Payment plans") && notes.starts_with("## From your notes"));
        let prompt = translate_prompt("fr", &minutes).unwrap();
        assert!(prompt.contains("into French") && prompt.ends_with("1. Staff met about the camp.\n2. **Camp:** It moved to March.\n3. None recorded.\n4. Payment plans"), "{prompt}");
        assert!(translate_prompt("hi", &minutes).is_none());
        let raw = "Voici :\n1. Le personnel s'est réuni.\n2) - **Camp :** Il a été déplacé en mars.\n3. None recorded.\n4. Plans de paiement — owner not confirmed\n";
        let out = finish_translation("fr", &minutes, &notes, raw).unwrap();
        assert_eq!(
            out,
            "## Vue d'ensemble\nLe personnel s'est réuni.\n\n## Points clés\n- **Camp :** Il a été déplacé en mars.\n\n## Décisions\nRien de noté.\n\n\
## Également abordé\n- Plans de paiement — responsable non confirmé\n\n## Vos notes\n- ring the bus company"
        );
        // A missing line, or nothing translated.
        assert!(finish_translation("fr", &minutes, &notes, &raw.replace("4. Plans de paiement — owner not confirmed", "")).is_none());
        assert!(finish_translation("fr", &minutes, &notes, "1. Staff met about the camp.\n2. **Camp:** It moved to March.\n3. None recorded.\n4. Plans").is_none());
        // Translating it again, or into another language, still works.
        let (m2, n2) = split_notes(&out);
        assert!(finish_translation("it", &m2, &n2, "1. a\n2. b\n3. c\n4. d").unwrap().starts_with("## Panoramica\na\n\n## Punti chiave\n- b"));
        assert_eq!(english_heading("Vos notes"), NOTES_HEADING);
        assert_eq!(local_phrases("Rien de noté.", 2), "Nessuno registrato.");
        for row in PHRASES {
            assert!(row.iter().all(|p| !p.is_empty()));
        }
    }
}

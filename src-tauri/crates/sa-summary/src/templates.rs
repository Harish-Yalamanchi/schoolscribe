//! Minutes templates for the kinds of meetings schools hold. Each template is a list of Markdown
//! sections with a short instruction for the model.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    #[serde(skip)]
    pub sections: &'static [(&'static str, &'static str)],
    /// Extra guidance for the model (e.g. sensitivity of student information).
    #[serde(skip)]
    pub note: &'static str,
}

pub const DEFAULT_TEMPLATE: &str = "staff";

const ACTIONS: (&str, &str) = (
    "Action items",
    "bullets: **Who** — what — by when. Only give a date if one was said for that task; otherwise write \"no date\". Write \"unassigned\" if nobody was named.",
);

pub static TEMPLATES: &[Template] = &[
    Template {
        id: "staff",
        name: "Staff meeting",
        description: "Whole-staff or team meeting with agenda items, decisions and actions.",
        sections: &[
            ("Overview", "2–3 sentences: what the meeting covered and its main outcomes"),
            ("Key points", "one bullet per agenda item or topic, starting with the topic in **bold**, then its important details in one or two sentences: keep days, dates, times, numbers and names"),
            ("Decisions", "bullets: what was agreed or confirmed, for example a plan or date going ahead, or a person saying they will take something on (those tasks also stay in Action items). Leave out ideas said with \"I think\", \"maybe\" or \"should\", and anything still undecided"),
            ACTIONS,
            ("Follow-ups and open questions", "bullets: questions left unanswered, things to be checked, and items put off to a later meeting"),
        ],
        note: "\"You\" is the staff member who recorded the meeting. Labels like \"Speaker 3\" are voices, not names: if a speaker is called by name, use the name and don't count them twice. Write for busy school staff: short, plain and professional.",
    },
    Template {
        id: "parent-teacher",
        name: "Parent–teacher meeting",
        description: "Conversation with a parent or carer about a student's learning and wellbeing.",
        sections: &[
            ("Overview", "2–3 sentences: who met and why"),
            ("Progress and strengths", "bullets"),
            ("Concerns raised", "bullets, noting who raised each one"),
            ("Agreed next steps", "bullets: what the school will do and what the family will do"),
            ACTIONS,
            ("Next contact", "when and how the school and family will next talk, if agreed"),
        ],
        note: "Write respectfully and factually about the student and family. Do not add opinions or diagnoses.",
    },
    Template {
        id: "wellbeing",
        name: "Student support / wellbeing",
        description: "Student support group, wellbeing or case meeting.",
        sections: &[
            ("Overview", "2–3 sentences: purpose of the meeting"),
            ("Current situation", "bullets: what was reported, by whom"),
            ("Strengths and protective factors", "bullets"),
            ("Supports agreed", "bullets: support, who provides it, how often"),
            ACTIONS,
            ("Review date", "the date of the next review if one was set, otherwise \"Not set\""),
        ],
        note: "This record may contain sensitive student information. Be factual, neutral and brief; record only what was said.",
    },
    Template {
        id: "learning-plan",
        name: "Individual learning plan review",
        description: "Review of a student's individual learning or education plan and adjustments.",
        sections: &[
            ("Overview", "2–3 sentences"),
            ("Goals reviewed", "bullets: each goal and the progress described"),
            ("Adjustments and supports", "bullets: classroom adjustments, aides, resources agreed"),
            ("New or changed goals", "bullets"),
            ACTIONS,
            ("Next review", "date if set, otherwise \"Not set\""),
        ],
        note: "Be factual and neutral about the student. Do not add diagnoses or opinions.",
    },
    Template {
        id: "department",
        name: "Department / faculty meeting",
        description: "Learning area meeting about curriculum, assessment and planning.",
        sections: &[
            ("Overview", "2–4 sentences"),
            ("Curriculum and assessment", "bullets: units, tasks, moderation, results discussed"),
            ("Decisions", "bullets"),
            ACTIONS,
            ("For the next meeting", "bullets"),
        ],
        note: "",
    },
    Template {
        id: "leadership",
        name: "Leadership team",
        description: "School leadership meeting about strategy, operations and risks.",
        sections: &[
            ("Overview", "2–4 sentences"),
            ("Items discussed", "bullets"),
            ("Decisions", "bullets"),
            ("Risks and issues", "bullets: issue and any mitigation agreed"),
            ACTIONS,
        ],
        note: "",
    },
    Template {
        id: "plc",
        name: "Professional learning (PLC)",
        description: "Professional learning community or teacher collaboration meeting.",
        sections: &[
            ("Focus", "1–2 sentences: the learning question or focus"),
            ("Evidence discussed", "bullets: student data, work samples, observations"),
            ("Strategies agreed", "bullets"),
            ACTIONS,
            ("Next steps", "bullets"),
        ],
        note: "",
    },
    Template {
        id: "council",
        name: "School council / committee",
        description: "Formal committee or school council meeting.",
        sections: &[
            ("Overview", "2–3 sentences"),
            ("Apologies and attendance", "only names mentioned in the transcript; otherwise \"Not recorded\""),
            ("Business discussed", "bullets, one per item"),
            ("Motions and decisions", "bullets: what was decided, and who moved/seconded if said"),
            ACTIONS,
            ("Next meeting", "date if mentioned, otherwise \"Not set\""),
        ],
        note: "Use a formal minute-taking tone.",
    },
];

pub fn by_id(id: Option<&str>) -> &'static Template {
    let id = id.unwrap_or(DEFAULT_TEMPLATE);
    TEMPLATES.iter().find(|t| t.id == id).unwrap_or(&TEMPLATES[0])
}

impl Template {
    /// "## Heading\n(instruction)\n…" for the prompt.
    pub fn sections_prompt(&self) -> String {
        self.sections.iter().map(|(h, i)| format!("## {h}\n({i})\n")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_unique_and_default_exists() {
        let mut ids: Vec<_> = TEMPLATES.iter().map(|t| t.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), TEMPLATES.len());
        assert_eq!(by_id(None).id, DEFAULT_TEMPLATE);
        assert_eq!(by_id(Some("nope")).id, DEFAULT_TEMPLATE);
        assert!(TEMPLATES.iter().all(|t| t.sections.iter().any(|s| s.0 == "Action items")));
    }
}

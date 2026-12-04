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
    "bullets: **Who** — what — by when. Name a person only if the task was given to them or they said they would do it; the person who raised an issue is not automatically its owner. Otherwise write \"owner not confirmed\". Only give a date if one was said for that task; otherwise write \"no date\".",
);

/// Shared wording: what counts as a decision (tested on the real model; vaguer wording gave either
/// "no decisions" or invented agreements).
const DECISIONS: &str = "bullets: what was agreed or confirmed, for example a plan or date going ahead, or a person saying \
they will take something on (those tasks also stay in Action items). Leave out ideas said with \"I think\", \"maybe\" or \
\"should\", and anything still undecided";

const OVERVIEW: &str = "2–3 sentences: what the meeting covered and its main outcomes";

/// One bold topic per item with its details: small models otherwise list scattered facts.
const TOPICS: &str = "one bullet per agenda item or topic, starting with the topic in **bold**, then its important details in \
one or two sentences: keep days, dates, times, numbers and names. At most 10 topics; merge related facts";

pub static TEMPLATES: &[Template] = &[
    Template {
        id: "staff",
        name: "Staff meeting",
        description: "Whole-staff or team meeting with agenda items, decisions and actions.",
        sections: &[
            ("Overview", OVERVIEW),
            ("Key points", TOPICS),
            ("Decisions", DECISIONS),
            ACTIONS,
            ("Follow-ups and open questions", "bullets: questions left unanswered, things to be checked, and items put off to a later meeting"),
        ],
        note: "Write for busy school staff: short, plain and professional.",
    },
    Template {
        id: "parent-teacher",
        name: "Parent–teacher meeting",
        description: "Conversation with a parent or carer about a student's learning and wellbeing.",
        sections: &[
            ("Overview", "2–3 sentences: who met (roles, such as class teacher and parent), about which student, and why"),
            ("Progress and strengths", "bullets: what the student is doing well, with the subject or example that was given"),
            ("Concerns raised", "bullets: each concern, who raised it (school or family), and any example given"),
            ("Agreed next steps", "bullets starting with **School** or **Family**: what each will do; only steps that were agreed"),
            ACTIONS,
            ("Next contact", "when and how the school and family will next talk (for example, an email in two weeks), if agreed; otherwise \"Not set\""),
        ],
        note: "Write respectfully and factually, as for a record the family may read. Do not add opinions, labels or diagnoses.",
    },
    Template {
        id: "wellbeing",
        name: "Student support / wellbeing",
        description: "Student support group, wellbeing or case meeting.",
        sections: &[
            ("Overview", "2–3 sentences: who met (roles) and the purpose of the meeting"),
            ("Current situation", "bullets: what was reported and by whom (their role), in neutral words"),
            ("Strengths and protective factors", "bullets: what is going well for the student, and the people or things that support them"),
            ("Supports agreed", "bullets: each support, who provides it, and how often or for how long"),
            ACTIONS,
            ("Review date", "the date of the next review if one was set, otherwise \"Not set\""),
        ],
        note: "This record may contain sensitive student information. Be factual, neutral and brief; record only what was said, \
and do not add opinions or diagnoses.",
    },
    Template {
        id: "learning-plan",
        name: "Individual learning plan review",
        description: "Review of a student's individual learning or education plan and adjustments.",
        sections: &[
            ("Overview", "2–3 sentences: whose plan was reviewed, who took part (roles), and the overall picture"),
            ("Goals reviewed", "one bullet per goal: the goal in **bold**, then the progress described and any evidence mentioned"),
            ("Adjustments and supports", "bullets: classroom adjustments, aide time, resources or assessment changes agreed, and who provides each"),
            ("New or changed goals", "bullets: new goals or changes to existing goals, only if they were agreed"),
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
            ("Overview", OVERVIEW),
            ("Curriculum and assessment", "one bullet per unit, task or topic, starting with it in **bold**, then the details: year level, dates, results and moderation"),
            ("Decisions", DECISIONS),
            ACTIONS,
            ("For the next meeting", "bullets: items held over, things to bring or prepare, and questions to come back to"),
        ],
        note: "",
    },
    Template {
        id: "leadership",
        name: "Leadership team",
        description: "School leadership meeting about strategy, operations and risks.",
        sections: &[
            ("Overview", OVERVIEW),
            ("Items discussed", TOPICS),
            ("Decisions", DECISIONS),
            ("Risks and issues", "bullets: each risk or issue, why it matters, and any mitigation or owner that was agreed"),
            ACTIONS,
        ],
        note: "Write concisely for a school leadership team.",
    },
    Template {
        id: "plc",
        name: "Professional learning (PLC)",
        description: "Professional learning community or teacher collaboration meeting.",
        sections: &[
            ("Focus", "1–2 sentences: the learning question or focus, and which students it is about"),
            ("Evidence discussed", "bullets: student data, work samples or observations, and what each showed"),
            ("Strategies agreed", "bullets: teaching strategies the team agreed to try, and with which classes; leave out ideas that were only suggested"),
            ACTIONS,
            ("Next steps", "bullets: what the team will look at or bring next time, and when it meets again if that was said"),
        ],
        note: "",
    },
    Template {
        id: "council",
        name: "School council / committee",
        description: "Formal committee or school council meeting.",
        sections: &[
            ("Overview", OVERVIEW),
            ("Apologies and attendance", "only names stated as present or as apologies; otherwise \"Not recorded\". Don't infer attendance from who spoke."),
            ("Business discussed", "one bullet per item of business, starting with it in **bold**, then the main points raised"),
            ("Motions and decisions", "bullets: each motion or decision; carried, lost or deferred only if said; mover and seconder only if named"),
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

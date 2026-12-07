//! The kinds of meetings schools hold: the heading over the topics, and what the model should cover.
//! Every kind also gets Decisions and Action items (see `sections`).

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// Heading over the discussed topics.
    #[serde(skip)]
    pub heading: &'static str,
    /// One sentence telling the model what this kind of meeting should cover ("" = any topic).
    #[serde(skip)]
    pub focus: &'static str,
    /// The meeting is about one student, so the minutes use their name. Other meetings leave students' names out.
    #[serde(skip)]
    pub about_student: bool,
}

pub const DEFAULT_TEMPLATE: &str = "staff";

pub static TEMPLATES: &[Template] = &[
    Template {
        id: "staff",
        name: "Staff meeting",
        description: "Whole-staff or team meeting: decisions, action items and key points by topic.",
        heading: "Key points",
        focus: "",
        about_student: false,
    },
    Template {
        id: "parent-teacher",
        name: "Parent–teacher meeting",
        description: "Conversation with a parent or carer about a student's learning and wellbeing.",
        heading: "What was discussed",
        focus: "It is a parent–teacher meeting: cover the student's strengths, each concern, and what the school and the family said they would do.",
        about_student: true,
    },
    Template {
        id: "wellbeing",
        name: "Student support / wellbeing",
        description: "Student support group, wellbeing or case meeting.",
        heading: "Situation and supports",
        focus: "It is a student support meeting: cover what was reported, what is going well, and each support that was talked about. Use neutral words.",
        about_student: true,
    },
    Template {
        id: "learning-plan",
        name: "Individual learning plan review",
        description: "Review of a student's individual learning or education plan and adjustments.",
        heading: "Goals and supports reviewed",
        focus: "It is a review of a student's learning plan: cover each goal and its progress, and each support or change that was talked about. Use neutral words.",
        about_student: true,
    },
    Template {
        id: "department",
        name: "Department / faculty meeting",
        description: "Learning area meeting about curriculum, assessment and planning.",
        heading: "Curriculum and planning",
        focus: "",
        about_student: false,
    },
    Template {
        id: "leadership",
        name: "Leadership team",
        description: "School leadership meeting about strategy, operations and risks.",
        heading: "Items discussed",
        focus: "",
        about_student: false,
    },
    Template {
        id: "plc",
        name: "Professional learning (PLC)",
        description: "Professional learning community or teacher collaboration meeting.",
        heading: "Evidence and strategies",
        focus: "It is a professional learning meeting: cover the results people shared, with their numbers, and the teaching strategies talked about.",
        about_student: false,
    },
    Template {
        id: "council",
        name: "School council / committee",
        description: "Formal committee or school council meeting.",
        heading: "Business discussed",
        focus: "It is a formal committee meeting: cover apologies, each item of business, and each motion and whether it was carried.",
        about_student: false,
    },
];

pub fn by_id(id: Option<&str>) -> &'static Template {
    let id = id.unwrap_or(DEFAULT_TEMPLATE);
    TEMPLATES.iter().find(|t| t.id == id).unwrap_or(&TEMPLATES[0])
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
        assert!(TEMPLATES.iter().all(|t| !t.heading.is_empty()));
    }
}

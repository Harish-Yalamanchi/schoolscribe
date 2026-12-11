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
    /// What its topics can be ("Think of …").
    #[serde(skip)]
    pub matters: &'static str,
    /// For minutes in one go: "a school staff meeting".
    #[serde(skip)]
    pub called: &'static str,
    /// For minutes in one go: what these meetings usually cover.
    #[serde(skip)]
    pub covers: &'static str,
}

pub const DEFAULT_TEMPLATE: &str = "staff";

const STAFF: &str = "what works well, problems and worries, people's time, what was asked for and why, rules, money, dates, changes and plans";
const STUDENT: &str = "strengths, worries, results, what helps, and what the school and the family will do";
const LEARNING: &str = "results with their numbers, what worked, what didn't and why, and what people will try next";
const COMMITTEE: &str = "what was carried, turned down or put off, money, buildings, rules, events and dates";

pub static TEMPLATES: &[Template] = &[
    Template {
        id: "staff",
        name: "Staff meeting",
        description: "Whole-staff or team meeting: overview, key points, decisions, action items and open questions.",
        heading: "Key points",
        focus: "",
        matters: STAFF,
        called: "a school staff meeting",
        covers: "timetables and release time, yard duties and breaks, events and key dates, curriculum and planning, professional learning, \
student matters, parent matters, budget and resources, and updates from leadership",
    },
    Template {
        id: "parent-teacher",
        name: "Parent–teacher meeting",
        description: "Conversation with a parent or carer about a student's learning and wellbeing.",
        heading: "What was discussed",
        focus: "It is a parent–teacher meeting: cover the student's strengths, each concern, and what the school and the family said they would do.",
        matters: STUDENT,
        called: "a parent–teacher meeting about one student",
        covers: "the student's strengths, learning and results, behaviour and friendships, wellbeing, attendance, homework and reading at \
home, supports at school, and what the school and the family will each do",
    },
    Template {
        id: "wellbeing",
        name: "Student support / wellbeing",
        description: "Student support group, wellbeing or case meeting.",
        heading: "Situation and supports",
        focus: "It is a student support meeting: cover what was reported, what is going well, and each support that was talked about. Use neutral words.",
        matters: STUDENT,
        called: "a student support (wellbeing) meeting. Use neutral, factual words",
        covers: "what was reported, what is going well, attendance, friendships and behaviour, supports in place and new ones, contact with \
the family, outside services, and who checks in and when",
    },
    Template {
        id: "learning-plan",
        name: "Individual learning plan review",
        description: "Review of a student's individual learning or education plan and adjustments.",
        heading: "Goals and supports reviewed",
        focus: "It is a review of a student's learning plan: cover each goal and its progress, and each support or change that was talked about. Use neutral words.",
        matters: STUDENT,
        called: "a review of a student's individual learning plan. Use neutral, factual words",
        covers: "each goal and its progress, results and evidence, adjustments and supports, what helps the student, the family's views, \
new goals, and the next review date",
    },
    Template {
        id: "department",
        name: "Department / faculty meeting",
        description: "Learning area meeting about curriculum, assessment and planning.",
        heading: "Curriculum and planning",
        focus: "",
        matters: STAFF,
        called: "a school department (faculty) meeting",
        covers: "curriculum and units, assessment and moderation, results and data, planning and resources, timetables, professional \
learning, budget, and key dates",
    },
    Template {
        id: "leadership",
        name: "Leadership team",
        description: "School leadership meeting about strategy, operations and risks.",
        heading: "Items discussed",
        focus: "",
        matters: STAFF,
        called: "a school leadership team meeting",
        covers: "staffing and timetables, budget and resources, student matters, parent and community matters, policies and compliance, \
risks, events and key dates, and school improvement plans",
    },
    Template {
        id: "plc",
        name: "Professional learning (PLC)",
        description: "Professional learning community or teacher collaboration meeting.",
        heading: "Evidence and strategies",
        focus: "It is a professional learning meeting: cover the results people shared, with their numbers, and the teaching strategies talked about.",
        matters: LEARNING,
        called: "a teachers' professional learning (PLC) meeting",
        covers: "results and data with their numbers, the question the team is working on, teaching strategies tried and how they went, \
evidence from classes, what to try next, and when to check again",
    },
    Template {
        id: "council",
        name: "School council / committee",
        description: "Formal committee or school council meeting.",
        heading: "Business discussed",
        focus: "It is a formal committee meeting: cover apologies, each item of business, and each motion and whether it was carried.",
        matters: COMMITTEE,
        called: "a school council or committee meeting",
        covers: "apologies and minutes, reports from the principal and on finance, each item of business, each motion and whether it was \
carried, lost or put off, buildings, events and key dates, and the next meeting",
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

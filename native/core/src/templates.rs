//! Page templates, with the original's contents.

use serde_json::{json, Value};

use crate::notes::{new_id, now};

pub struct Template {
    pub id: &'static str,
    pub category: &'static str,
    pub label: &'static str,
    pub about: &'static str,
}

const fn of(id: &'static str, category: &'static str, label: &'static str, about: &'static str) -> Template {
    Template { id, category, label, about }
}

pub const TEMPLATES: [Template; 9] = [
    of("blank", "Blank", "Blank page", "An empty page."),
    of("meeting-simple", "Business", "Simple Meeting Notes", "Agenda, attendees, notes and action items."),
    of("meeting-detailed", "Business", "Detailed Meeting Notes", "Objective, discussion, decisions and follow-ups."),
    of("todo", "Planners", "To Do List", "Prioritized checklist."),
    of("weekly", "Planners", "Weekly Planner", "A table for each day of the week."),
    of("project", "Business", "Project Overview", "Goals, milestones, team and risks."),
    of("lecture", "Academic", "Lecture Notes", "Cue column, notes and summary."),
    of("journal", "Personal", "Daily Journal", "Gratitude, highlights and tomorrow."),
    of("recipe", "Personal", "Recipe", "Ingredients and steps."),
];

fn tag(id: &str) -> String {
    let done = if id == "todo" { " data-done=\"false\"" } else { "" };
    format!("<span class=\"nt-tag\" data-tag=\"{id}\"{done} contenteditable=\"false\"></span>")
}

/// The title and the notes of a template.
pub fn build(id: &str) -> (String, Value) {
    let (today, todo) = (crate::dates::long(&now()), format!("<p>{}</p>", tag("todo")));
    let (title, notes): (&str, Vec<(u32, u32, u32, String)>) = match id {
        "meeting-simple" => ("Meeting Notes", vec![(48, 140, 560, format!("<h2>Meeting Details</h2><p>Date: {today}</p><p>Location: </p><h2>Agenda</h2><ol><li><br></li></ol><h2>Attendees</h2><ul><li><br></li></ul><h2>Notes</h2><p><br></p><h2>Action Items</h2>{todo}"))]),
        "meeting-detailed" => ("Project Meeting", vec![(48, 140, 600, format!("<h2>Meeting Details</h2><table><tbody><tr><th>Date</th><td>{today}</td></tr><tr><th>Time</th><td><br></td></tr><tr><th>Location</th><td><br></td></tr><tr><th>Facilitator</th><td><br></td></tr></tbody></table><h2>Objective</h2><p><br></p><h2>Discussion</h2><ul><li><br></li></ul><h2>Decisions</h2><ul><li><br></li></ul><h2>Follow-up</h2>{todo}<h2>Next Meeting</h2><p><br></p>"))]),
        "todo" => ("To Do List", vec![(48, 140, 420, format!("<h3>High priority</h3>{todo}{todo}<h3>Medium priority</h3>{todo}{todo}<h3>Low priority</h3>{todo}"))]),
        "weekly" => {
            let days = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"].map(|d| format!("<tr><td>{d}</td><td><br></td><td><br></td></tr>")).concat();
            ("Weekly Planner", vec![(48, 140, 720, format!("<table><tbody><tr><th>Day</th><th>Plans</th><th>Notes</th></tr>{days}</tbody></table>"))])
        }
        "project" => {
            let row = format!("<tr>{}</tr>", "<td><br></td>".repeat(4));
            ("Project Overview", vec![(48, 140, 600, format!("<h2>Summary</h2><p><br></p><h2>Goals</h2><ul><li><br></li></ul><h2>Milestones</h2><table><tbody><tr><th>Milestone</th><th>Owner</th><th>Due</th><th>Status</th></tr>{row}{row}</tbody></table><h2>Team</h2><ul><li><br></li></ul><h2>Risks</h2><p>{}<br></p>", tag("critical")))])
        }
        "lecture" => (
            "Lecture Notes",
            vec![(48, 140, 200, format!("<h3>Questions and cues</h3><p>{}<br></p>", tag("question"))), (290, 140, 480, format!("<h3>Notes</h3><p>Course: </p><p>Date: {today}</p><p><br></p>")), (48, 420, 722, "<h3>Summary</h3><p><br></p>".into())],
        ),
        "journal" => (&today, vec![(48, 140, 520, format!("<h3>Today I am grateful for</h3><ul><li><br></li></ul><h3>Highlights</h3><p><br></p><h3>What I learned</h3><p><br></p><h3>Tomorrow</h3>{todo}"))]),
        "recipe" => ("Recipe", vec![(48, 140, 260, "<h3>Ingredients</h3><ul><li><br></li></ul>".into()), (340, 140, 420, "<h3>Steps</h3><ol><li><br></li></ol><h3>Notes</h3><p><br></p>".into())]),
        _ => ("", Vec::new()),
    };
    (title.to_owned(), notes.into_iter().map(|(x, y, w, html)| json!({ "id": new_id('o'), "x": x, "y": y, "w": w, "html": html })).collect())
}

#[cfg(test)]
mod tests {
    use crate::parts::{parts, Part};

    #[test]
    fn every_template_can_be_written_in() {
        for t in super::TEMPLATES {
            let (_, notes) = super::build(t.id);
            assert_eq!(notes.as_array().unwrap().is_empty(), t.id == "blank");
            for note in notes.as_array().unwrap() {
                let html = note["html"].as_str().unwrap();
                assert!(parts(html).iter().all(|p| !matches!(p, Part::Other { .. })), "{}", t.id);
                assert_eq!(crate::html::sanitize(html), html);
            }
        }
    }
}

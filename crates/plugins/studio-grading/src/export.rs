use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;

use studio_plugin::UserId;
use studio_ports::roster::RosterEntry;
use time::format_description::well_known::Rfc3339;

use crate::service::{Marks, Person};
use crate::store::{Assignment, Submission};

const HEADER: [&str; 15] = [
    "roll_number",
    "student",
    "email",
    "status",
    "points",
    "points_possible",
    "released",
    "submitted_at",
    "late",
    "points_from_checks",
    "adjusted",
    "state",
    "enrolled",
    "student_id",
    "submission_id",
];
const NOT_SUBMITTED: &str = "not submitted";
const NOT_GRADED: &str = "not graded yet";

struct Row {
    roll_number: String,
    name: String,
    email: String,
    student: Option<UserId>,
    enrolled: bool,
}

pub fn grades_csv(
    marks: &Marks,
    class: Vec<RosterEntry>,
    people: &HashMap<UserId, Person>,
) -> String {
    let latest = by_student(&marks.submissions);
    let mut csv = line(HEADER.iter().map(|&field| field.to_owned()));
    for row in rows(class, latest.keys().copied(), people) {
        let submission = row
            .student
            .and_then(|student| latest.get(&student).copied());
        csv.push_str(&line(grade_fields(&marks.assignment, row, submission)));
    }
    csv
}

pub fn batch_csv(
    labs: &[Marks],
    class: Vec<RosterEntry>,
    people: &HashMap<UserId, Person>,
) -> String {
    let latest: Vec<HashMap<UserId, &Submission>> = labs
        .iter()
        .map(|lab| by_student(&lab.submissions))
        .collect();
    let possible: u32 = labs
        .iter()
        .map(|lab| lab.assignment.points_possible.get())
        .sum();
    let titles = labs.iter().map(|lab| {
        let held_back = if lab.assignment.released_at.is_some() {
            ""
        } else {
            ", not released"
        };
        format!(
            "{} (out of {}{held_back})",
            lab.assignment.title, lab.assignment.points_possible
        )
    });
    let mut csv = line(
        ["roll_number", "student", "email", "enrolled"]
            .into_iter()
            .map(str::to_owned)
            .chain(titles)
            .chain(["total", "total_possible", "percentage"].map(str::to_owned)),
    );
    let submitted = latest.iter().flat_map(|lab| lab.keys().copied());
    for row in rows(class, submitted, people) {
        let mut total = 0;
        let mut cells = Vec::with_capacity(labs.len());
        for lab in &latest {
            let submission = row.student.and_then(|student| lab.get(&student));
            cells.push(match submission.map(|submission| points(submission)) {
                None => NOT_SUBMITTED.to_owned(),
                Some(None) => NOT_GRADED.to_owned(),
                Some(Some(points)) => {
                    total += points;
                    points.to_string()
                }
            });
        }
        let percentage = if possible == 0 {
            String::new()
        } else {
            format!("{:.1}", f64::from(total) * 100.0 / f64::from(possible))
        };
        csv.push_str(&line(
            [row.roll_number, row.name, row.email, yes(row.enrolled)]
                .into_iter()
                .chain(cells)
                .chain([total.to_string(), possible.to_string(), percentage]),
        ));
    }
    csv
}

fn by_student(submissions: &[Submission]) -> HashMap<UserId, &Submission> {
    submissions
        .iter()
        .map(|submission| (submission.student, submission))
        .collect()
}

fn rows(
    class: Vec<RosterEntry>,
    submitted: impl Iterator<Item = UserId>,
    people: &HashMap<UserId, Person>,
) -> Vec<Row> {
    let mut rows: Vec<Row> = class
        .into_iter()
        .map(|entry| Row {
            student: entry
                .person
                .map(|person| UserId::from_uuid(person.as_uuid())),
            roll_number: entry.roll_number,
            name: entry.display_name,
            email: entry.email,
            enrolled: true,
        })
        .collect();
    rows.sort_by(|left, right| left.roll_number.cmp(&right.roll_number));
    let listed: HashSet<UserId> = rows.iter().filter_map(|row| row.student).collect();
    let left: HashSet<UserId> = submitted
        .filter(|student| !listed.contains(student))
        .collect();
    let mut former: Vec<Row> = left
        .into_iter()
        .map(|student| {
            let person = people.get(&student);
            Row {
                roll_number: String::new(),
                name: person.map(|person| person.name.clone()).unwrap_or_default(),
                email: person
                    .and_then(|person| person.email.clone())
                    .unwrap_or_default(),
                student: Some(student),
                enrolled: false,
            }
        })
        .collect();
    former.sort_by(|left, right| {
        (&left.name, left.student.map(UserId::as_uuid))
            .cmp(&(&right.name, right.student.map(UserId::as_uuid)))
    });
    rows.append(&mut former);
    rows
}

fn points(submission: &Submission) -> Option<u32> {
    submission.adjusted_points.or(submission.points_earned)
}

fn yes(holds: bool) -> String {
    if holds { "yes" } else { "no" }.to_owned()
}

fn grade_fields(
    assignment: &Assignment,
    row: Row,
    submission: Option<&Submission>,
) -> [String; 15] {
    let count = |points: Option<u32>| points.map(|points| points.to_string()).unwrap_or_default();
    let status = match submission {
        None => NOT_SUBMITTED,
        Some(submission) if points(submission).is_some() => "graded",
        Some(submission) if submission.late => "late",
        Some(_) => "submitted",
    };
    let possible = submission
        .and_then(|submission| submission.points_possible)
        .unwrap_or(assignment.points_possible);
    [
        row.roll_number,
        row.name,
        row.email,
        status.to_owned(),
        count(submission.and_then(points)),
        NonZeroU32::get(possible).to_string(),
        yes(assignment.released_at.is_some()),
        submission
            .and_then(|submission| submission.submitted_at.format(&Rfc3339).ok())
            .unwrap_or_default(),
        submission
            .map(|submission| yes(submission.late))
            .unwrap_or_default(),
        count(submission.and_then(|submission| submission.points_earned)),
        submission
            .map(|submission| yes(submission.adjusted_points.is_some()))
            .unwrap_or_default(),
        submission
            .map(|submission| submission.state.label().to_owned())
            .unwrap_or_default(),
        yes(row.enrolled),
        row.student
            .map(|student| student.as_uuid().to_string())
            .unwrap_or_default(),
        submission
            .map(|submission| submission.id.to_string())
            .unwrap_or_default(),
    ]
}

fn line(fields: impl IntoIterator<Item = String>) -> String {
    let mut line = fields
        .into_iter()
        .map(|field| quoted(&field))
        .collect::<Vec<_>>()
        .join(",");
    line.push_str("\r\n");
    line
}

fn quoted(field: &str) -> String {
    let inert = if field.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{field}")
    } else {
        field.to_owned()
    };
    if inert.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", inert.replace('"', "\"\""))
    } else {
        inert
    }
}

#[cfg(test)]
mod tests {
    use super::quoted;

    #[test]
    fn quotes_fields_holding_separators_and_quotes() {
        assert_eq!(quoted("Sharma, Aarav"), "\"Sharma, Aarav\"");
        assert_eq!(quoted("the \"best\" run"), "\"the \"\"best\"\" run\"");
        assert_eq!(quoted("Meera Iyer"), "Meera Iyer");
    }

    #[test]
    fn keeps_spreadsheet_formulas_inert() {
        assert_eq!(quoted("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(quoted("+91 98450"), "'+91 98450");
    }
}

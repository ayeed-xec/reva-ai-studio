use std::collections::HashMap;

use studio_plugin::UserId;
use time::format_description::well_known::Rfc3339;

use crate::store::Submission;

const HEADER: [&str; 9] = [
    "student",
    "student_id",
    "submission_id",
    "submitted_at",
    "state",
    "points_from_checks",
    "points",
    "points_possible",
    "adjusted",
];

pub fn grades_csv(submissions: &[Submission], names: &HashMap<UserId, String>) -> String {
    let mut csv = line(HEADER.iter().map(|&field| field.to_owned()));
    let mut rows: Vec<(&str, &Submission)> = submissions
        .iter()
        .map(|submission| {
            let name = names.get(&submission.student).map_or("", String::as_str);
            (name, submission)
        })
        .collect();
    rows.sort_by(|left, right| left.0.cmp(right.0));
    for (name, submission) in rows {
        csv.push_str(&line(row(name, submission)));
    }
    csv
}

fn row(name: &str, submission: &Submission) -> [String; 9] {
    let count = |points: Option<u32>| points.map(|points| points.to_string()).unwrap_or_default();
    [
        name.to_owned(),
        submission.student.as_uuid().to_string(),
        submission.id.to_string(),
        submission.submitted_at.format(&Rfc3339).unwrap_or_default(),
        submission.state.label().to_owned(),
        count(submission.points_earned),
        count(submission.adjusted_points.or(submission.points_earned)),
        count(submission.points_possible.map(std::num::NonZeroU32::get)),
        if submission.adjusted_points.is_some() {
            "yes".to_owned()
        } else {
            "no".to_owned()
        },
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

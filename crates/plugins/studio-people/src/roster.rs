use std::collections::HashMap;
use std::collections::hash_map::Entry;

use csv::{ReaderBuilder, StringRecord, Trim};
use serde::Serialize;

pub(crate) const MAX_ROWS: usize = 1000;
const MAX_ROLL_NUMBER_CHARS: usize = 20;
const MAX_NAME_CHARS: usize = 120;
const MAX_EMAIL_CHARS: usize = 254;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Enrolment {
    pub roll_number: String,
    pub display_name: String,
    pub email: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct RowError {
    pub line: u64,
    pub roll_number: Option<String>,
    pub message: String,
}

#[derive(Debug)]
pub(crate) struct RosterRow {
    pub line: u64,
    pub enrolment: Enrolment,
}

#[derive(Debug, Default)]
pub(crate) struct Roster {
    pub rows_read: usize,
    pub rows: Vec<RosterRow>,
    pub errors: Vec<RowError>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum RosterRefused {
    #[error(
        "The file is empty. Export the class list as CSV with the columns roll_number, name and email."
    )]
    Empty,
    #[error(
        "The header row has no {0} column. The first row must name the columns roll_number, name and email."
    )]
    MissingColumn(&'static str),
    #[error("The file has a header row but no students. Add one row per student and try again.")]
    NoStudents,
    #[error(
        "The file has more than {MAX_ROWS} students; one import takes at most {MAX_ROWS}. Split the class list by batch."
    )]
    TooManyRows,
    #[error("The header row could not be read ({0}). Save the class list as CSV and try again.")]
    Unreadable(String),
}

struct Columns {
    roll_number: usize,
    name: usize,
    email: usize,
}

impl Columns {
    fn find(header: &StringRecord) -> Result<Self, RosterRefused> {
        let position = |wanted: &'static str| {
            header
                .iter()
                .position(|column| column_key(column) == wanted)
                .ok_or(RosterRefused::MissingColumn(wanted))
        };
        Ok(Self {
            roll_number: position("roll_number")?,
            name: position("name")?,
            email: position("email")?,
        })
    }
}

fn column_key(column: &str) -> String {
    column.trim().to_lowercase().replace([' ', '-'], "_")
}

pub(crate) fn parse(text: &str) -> Result<Roster, RosterRefused> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut reader = ReaderBuilder::new()
        .flexible(true)
        .trim(Trim::All)
        .from_reader(text.as_bytes());
    let header = reader
        .headers()
        .map_err(|error| RosterRefused::Unreadable(error.to_string()))?
        .clone();
    if header.iter().all(str::is_empty) {
        return Err(RosterRefused::Empty);
    }
    let columns = Columns::find(&header)?;
    let mut roster = Roster::default();
    let mut seen = Seen::default();
    for record in reader.records() {
        match record {
            Ok(record) if record.iter().all(str::is_empty) => {}
            Ok(record) => {
                roster.rows_read += 1;
                if roster.rows_read > MAX_ROWS {
                    return Err(RosterRefused::TooManyRows);
                }
                let line = record.position().map_or(0, csv::Position::line);
                match student(&record, &columns).and_then(|student| seen.admit(line, student)) {
                    Ok(student) => roster.rows.push(RosterRow {
                        line,
                        enrolment: student,
                    }),
                    Err(invalid) => roster.errors.push(invalid.at(line)),
                }
            }
            Err(error) => {
                roster.rows_read += 1;
                roster.errors.push(RowError {
                    line: error.position().map_or(0, csv::Position::line),
                    roll_number: None,
                    message: format!("This row could not be read: {error}."),
                });
            }
        }
    }
    if roster.rows_read == 0 {
        return Err(RosterRefused::NoStudents);
    }
    Ok(roster)
}

struct Invalid {
    roll_number: Option<String>,
    message: String,
}

impl Invalid {
    fn at(self, line: u64) -> RowError {
        RowError {
            line,
            roll_number: self.roll_number,
            message: self.message,
        }
    }
}

#[derive(Default)]
struct Seen {
    roll_numbers: HashMap<String, u64>,
    emails: HashMap<String, u64>,
}

impl Seen {
    fn admit(&mut self, line: u64, student: Enrolment) -> Result<Enrolment, Invalid> {
        let refuse = |message: String| Invalid {
            roll_number: Some(student.roll_number.clone()),
            message,
        };
        if let Some(first) = self.roll_numbers.get(&student.roll_number) {
            return Err(refuse(format!(
                "Roll number {} is also on line {first}. Keep one row per student.",
                student.roll_number
            )));
        }
        match self.emails.entry(student.email.clone()) {
            Entry::Occupied(first) => {
                return Err(refuse(format!(
                    "The email address {} is also on line {}. Each student needs their own address.",
                    student.email,
                    first.get()
                )));
            }
            Entry::Vacant(slot) => {
                slot.insert(line);
            }
        }
        self.roll_numbers.insert(student.roll_number.clone(), line);
        Ok(student)
    }
}

fn student(record: &StringRecord, columns: &Columns) -> Result<Enrolment, Invalid> {
    let field = |index: usize| record.get(index).unwrap_or_default();
    let roll_number = field(columns.roll_number).to_uppercase();
    let refuse = |message: String| Invalid {
        roll_number: (!roll_number.is_empty()).then(|| roll_number.clone()),
        message,
    };
    if roll_number.is_empty() {
        return Err(refuse("The roll number is blank.".to_owned()));
    }
    if roll_number.chars().count() > MAX_ROLL_NUMBER_CHARS
        || !roll_number.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return Err(refuse(format!(
            "The roll number {roll_number} may hold only letters and digits, at most {MAX_ROLL_NUMBER_CHARS} of them."
        )));
    }
    let display_name = field(columns.name)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if display_name.is_empty() {
        return Err(refuse("The name is blank.".to_owned()));
    }
    if display_name.chars().count() > MAX_NAME_CHARS {
        return Err(refuse(format!(
            "The name is longer than {MAX_NAME_CHARS} characters."
        )));
    }
    let email = field(columns.email).to_lowercase();
    if email.is_empty() {
        return Err(refuse("The email address is blank.".to_owned()));
    }
    if !is_email(&email) {
        return Err(refuse(format!("{email} is not an email address.")));
    }
    Ok(Enrolment {
        roll_number,
        display_name,
        email,
    })
}

fn is_email(text: &str) -> bool {
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    let labels: Vec<&str> = domain.split('.').collect();
    text.chars().count() <= MAX_EMAIL_CHARS
        && !local.is_empty()
        && !text.chars().any(char::is_whitespace)
        && !domain.contains('@')
        && labels.len() >= 2
        && labels.iter().all(|label| !label.is_empty())
}

#[cfg(test)]
mod tests {
    use super::{MAX_ROWS, RosterRefused, is_email, parse};

    #[test]
    fn reads_students_and_normalises_their_fields() -> Result<(), RosterRefused> {
        let roster = parse(
            "\u{feff}Roll Number,Name,Email,Section\n r23cs0001 , Diya   Patel ,Diya.Patel@Example.EDU,A\n",
        )?;

        assert_eq!(roster.errors.len(), 0);
        let student = &roster.rows[0].enrolment;
        assert_eq!(student.roll_number, "R23CS0001");
        assert_eq!(student.display_name, "Diya Patel");
        assert_eq!(student.email, "diya.patel@example.edu");
        assert_eq!(roster.rows[0].line, 2);
        Ok(())
    }

    #[test]
    fn reports_each_bad_row_with_its_line_and_keeps_the_good_ones() -> Result<(), RosterRefused> {
        let roster = parse(
            "roll_number,name,email\n\
             R23CS0001,Diya Patel,diya@example.edu\n\
             ,No Roll,noroll@example.edu\n\
             R23CS0003,,blank.name@example.edu\n\
             R23CS0004,Bad Email,not-an-address\n\
             R23 CS,Spaced Roll,spaced@example.edu\n\
             R23CS0001,Repeat Roll,repeat@example.edu\n\
             R23CS0007,Repeat Email,diya@example.edu\n",
        )?;

        assert_eq!(roster.rows_read, 7);
        assert_eq!(roster.rows.len(), 1);
        let lines: Vec<u64> = roster.errors.iter().map(|error| error.line).collect();
        assert_eq!(lines, [3, 4, 5, 6, 7, 8]);
        assert_eq!(roster.errors[0].message, "The roll number is blank.");
        assert_eq!(roster.errors[0].roll_number, None);
        assert_eq!(roster.errors[1].roll_number.as_deref(), Some("R23CS0003"));
        assert_eq!(
            roster.errors[4].message,
            "Roll number R23CS0001 is also on line 2. Keep one row per student."
        );
        assert_eq!(
            roster.errors[5].message,
            "The email address diya@example.edu is also on line 2. Each student needs their own address."
        );
        Ok(())
    }

    #[test]
    fn a_short_row_reports_the_missing_field() -> Result<(), RosterRefused> {
        let roster = parse("roll_number,name,email\nR23CS0001,Diya Patel\n")?;

        assert_eq!(roster.errors[0].message, "The email address is blank.");
        Ok(())
    }

    #[test]
    fn refuses_a_header_without_the_required_columns() {
        assert_eq!(
            parse("roll_number,full_name,email\nR1,A,a@example.edu\n").err(),
            Some(RosterRefused::MissingColumn("name"))
        );
    }

    #[test]
    fn refuses_an_empty_file_and_a_file_with_only_a_header() {
        assert_eq!(parse("").err(), Some(RosterRefused::Empty));
        assert_eq!(
            parse("roll_number,name,email\n").err(),
            Some(RosterRefused::NoStudents)
        );
    }

    #[test]
    fn refuses_more_rows_than_one_import_takes() {
        let rows = (0..=MAX_ROWS)
            .map(|index| format!("R{index},Student {index},s{index}@example.edu\n"))
            .collect::<Vec<_>>()
            .concat();

        assert_eq!(
            parse(&format!("roll_number,name,email\n{rows}")).err(),
            Some(RosterRefused::TooManyRows)
        );
    }

    #[test]
    fn accepts_only_plausible_email_addresses() {
        for (address, plausible) in [
            ("a@example.edu", true),
            ("a.b+c@dept.example.edu", true),
            ("a@example", false),
            ("a@@example.edu", false),
            ("@example.edu", false),
            ("a@.example.edu", false),
            ("a@example..edu", false),
            ("a b@example.edu", false),
        ] {
            assert_eq!(is_email(address), plausible, "{address}");
        }
    }
}

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::roster::{Enrolment, Roster, RowError};

#[derive(Debug)]
pub(crate) struct RosterPlan {
    pub additions: Vec<Enrolment>,
    pub updates: Vec<Enrolment>,
    pub unchanged: usize,
    pub not_in_file: usize,
    pub rows_read: usize,
    pub errors: Vec<RowError>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct RosterReport {
    pub rows: usize,
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub not_in_file: usize,
    pub errors: Vec<RowError>,
}

pub(crate) fn plan(roster: &Roster, enrolled: &[Enrolment]) -> RosterPlan {
    let by_roll_number: HashMap<&str, &Enrolment> = enrolled
        .iter()
        .map(|student| (student.roll_number.as_str(), student))
        .collect();
    let email_holders: HashMap<&str, &str> = enrolled
        .iter()
        .map(|student| (student.email.as_str(), student.roll_number.as_str()))
        .collect();
    let in_file: HashSet<&str> = roster
        .rows
        .iter()
        .map(|row| row.enrolment.roll_number.as_str())
        .collect();
    let not_in_file = enrolled
        .iter()
        .filter(|student| !in_file.contains(student.roll_number.as_str()))
        .count();

    let mut errors = roster.errors.clone();
    let mut additions = Vec::new();
    let mut updates = Vec::new();
    let mut unchanged = 0;
    for row in &roster.rows {
        let student = &row.enrolment;
        if let Some(holder) = email_holders.get(student.email.as_str()) {
            if *holder != student.roll_number && !in_file.contains(holder) {
                errors.push(RowError {
                    line: row.line,
                    roll_number: Some(student.roll_number.clone()),
                    message: format!(
                        "The email address {} already belongs to {holder} in this batch.",
                        student.email
                    ),
                });
                continue;
            }
        }
        match by_roll_number.get(student.roll_number.as_str()) {
            None => additions.push(student.clone()),
            Some(current) if *current == student => unchanged += 1,
            Some(_) => updates.push(student.clone()),
        }
    }
    errors.sort_by_key(|error| error.line);
    RosterPlan {
        additions,
        updates,
        unchanged,
        not_in_file,
        rows_read: roster.rows_read,
        errors,
    }
}

impl RosterPlan {
    pub(crate) fn report(&self) -> RosterReport {
        RosterReport {
            rows: self.rows_read,
            added: self.additions.len(),
            updated: self.updates.len(),
            unchanged: self.unchanged,
            not_in_file: self.not_in_file,
            errors: self.errors.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::plan;
    use crate::roster::{Enrolment, RosterRefused, parse};

    fn enrolled(roll_number: &str, display_name: &str, email: &str) -> Enrolment {
        Enrolment {
            roll_number: roll_number.to_owned(),
            display_name: display_name.to_owned(),
            email: email.to_owned(),
        }
    }

    #[test]
    fn sorts_rows_into_added_updated_and_unchanged() -> Result<(), RosterRefused> {
        let roster = parse(
            "roll_number,name,email\n\
             R1,Diya Patel,diya@example.edu\n\
             R2,Sneha Kulkarni,sneha.k@example.edu\n\
             R3,Arjun Gowda,arjun@example.edu\n",
        )?;
        let current = [
            enrolled("R1", "Diya Patel", "diya@example.edu"),
            enrolled("R2", "Sneha Kulkarni", "sneha@example.edu"),
            enrolled("R9", "Left Batch", "left@example.edu"),
        ];

        let report = plan(&roster, &current).report();

        assert_eq!(
            (
                report.rows,
                report.added,
                report.updated,
                report.unchanged,
                report.not_in_file
            ),
            (3, 1, 1, 1, 1)
        );
        assert_eq!(report.errors.len(), 0);
        Ok(())
    }

    #[test]
    fn the_same_roster_against_its_own_result_changes_nothing() -> Result<(), RosterRefused> {
        let text = "roll_number,name,email\nR1,Diya Patel,diya@example.edu\n";
        let current = [enrolled("R1", "Diya Patel", "diya@example.edu")];

        let planned = plan(&parse(text)?, &current);

        assert_eq!(planned.additions.len() + planned.updates.len(), 0);
        assert_eq!(planned.unchanged, 1);
        Ok(())
    }

    #[test]
    fn refuses_an_email_held_by_another_enrolled_student() -> Result<(), RosterRefused> {
        let roster = parse("roll_number,name,email\nR2,New Student,diya@example.edu\n")?;
        let current = [enrolled("R1", "Diya Patel", "diya@example.edu")];

        let report = plan(&roster, &current).report();

        assert_eq!(report.added, 0);
        assert_eq!(
            report.errors[0].message,
            "The email address diya@example.edu already belongs to R1 in this batch."
        );
        Ok(())
    }

    #[test]
    fn allows_two_students_to_swap_email_addresses() -> Result<(), RosterRefused> {
        let roster = parse(
            "roll_number,name,email\nR1,Diya Patel,sneha@example.edu\nR2,Sneha Kulkarni,diya@example.edu\n",
        )?;
        let current = [
            enrolled("R1", "Diya Patel", "diya@example.edu"),
            enrolled("R2", "Sneha Kulkarni", "sneha@example.edu"),
        ];

        let report = plan(&roster, &current).report();

        assert_eq!(report.errors.len(), 0);
        assert_eq!(report.updated, 2);
        Ok(())
    }
}

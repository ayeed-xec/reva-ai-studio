mod store;

use std::collections::HashMap;

use async_trait::async_trait;
use sqlx::PgPool;
use studio_ports::live_class::{LiveClassError, StudentProgress, WorkProgress, WorkState};
use studio_ports::roster::PersonId;
use uuid::Uuid;

pub struct SubmissionStandings {
    pool: PgPool,
}

impl SubmissionStandings {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn state_of(graded: u32, expected: u32, stuck: bool) -> WorkState {
    if stuck {
        WorkState::Stuck
    } else if expected > 0 && graded == expected {
        WorkState::Done
    } else {
        WorkState::Working
    }
}

#[async_trait]
impl WorkProgress for SubmissionStandings {
    async fn progress(
        &self,
        students: &[PersonId],
        assignments: &[Uuid],
    ) -> Result<Vec<StudentProgress>, LiveClassError> {
        let ids: Vec<Uuid> = students.iter().map(|student| student.as_uuid()).collect();
        let rows = store::latest_standings(&self.pool, &ids, assignments)
            .await
            .map_err(|error| LiveClassError::Unavailable(error.to_string()))?;
        let found: HashMap<Uuid, (u32, u32, bool)> = rows
            .into_iter()
            .map(|row| {
                (
                    row.student,
                    (
                        u32::try_from(row.graded).unwrap_or(u32::MAX),
                        u32::try_from(row.expected).unwrap_or(u32::MAX),
                        row.stuck,
                    ),
                )
            })
            .collect();
        Ok(students
            .iter()
            .map(|&student| {
                let (graded, expected, stuck) = found
                    .get(&student.as_uuid())
                    .copied()
                    .unwrap_or((0, 0, false));
                StudentProgress {
                    student,
                    state: state_of(graded, expected, stuck),
                    graded,
                    expected,
                }
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_submission_outranks_finished_work() {
        assert_eq!(state_of(2, 2, true), WorkState::Stuck);
    }

    #[test]
    fn every_lab_graded_is_done() {
        assert_eq!(state_of(2, 2, false), WorkState::Done);
    }

    #[test]
    fn some_labs_graded_is_still_working() {
        assert_eq!(state_of(1, 2, false), WorkState::Working);
    }

    #[test]
    fn nothing_to_grade_is_never_done() {
        assert_eq!(state_of(0, 0, false), WorkState::Working);
    }
}

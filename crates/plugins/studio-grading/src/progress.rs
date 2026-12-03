use async_trait::async_trait;
use sqlx::PgPool;
use studio_ports::roster::PersonId;
use studio_ports::submissions::{Stage, StudentProgress, Submissions, SubmissionsError};
use uuid::Uuid;

use crate::store::{self, ProgressRow};

pub struct SubmissionRecords {
    pool: PgPool,
}

impl SubmissionRecords {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl Submissions for SubmissionRecords {
    async fn progress(
        &self,
        assignments: &[Uuid],
    ) -> Result<Vec<StudentProgress>, SubmissionsError> {
        Ok(store::progress(&self.pool, assignments)
            .await
            .map_err(|error| SubmissionsError::Unavailable(error.to_string()))?
            .into_iter()
            .map(|row| student_progress(&row))
            .collect())
    }
}

fn student_progress(row: &ProgressRow) -> StudentProgress {
    let stage = match (row.submitted, row.graded) {
        (_, true) => Stage::Graded,
        (true, false) => Stage::Submitted,
        (false, false) => Stage::NotStarted,
    };
    StudentProgress {
        assignment: row.assignment,
        person: PersonId::from_uuid(row.student),
        stage,
        extended_to: row.extended_to,
    }
}

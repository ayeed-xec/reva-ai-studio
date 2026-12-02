use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sqlx::PgTransaction;
use studio_db::jobs::{JobId, NewJob};
use studio_db::store;
use studio_plugin::{Job, JobHandler};
use time::OffsetDateTime;

use crate::GradingPorts;
use crate::domain::SubmissionId;
use crate::error::Error;
use crate::service;

#[derive(Serialize, Deserialize)]
pub struct GradeSubmission {
    pub submission: SubmissionId,
}

impl Job for GradeSubmission {
    const KIND: &'static str = "grading.grade";
}

pub async fn enqueue(
    transaction: &mut PgTransaction<'_>,
    submission: SubmissionId,
    now: OffsetDateTime,
) -> Result<(), Error> {
    let payload = serde_json::to_value(GradeSubmission { submission })?;
    let key = submission.to_string();
    let job = NewJob {
        id: JobId::generate(),
        kind: GradeSubmission::KIND,
        idempotency_key: &key,
        payload: &payload,
        max_attempts: GradeSubmission::MAX_ATTEMPTS,
        run_at: now,
    };
    store::enqueue_job(&mut **transaction, &job).await?;
    Ok(())
}

pub fn handlers(ports: &Arc<GradingPorts>) -> Vec<JobHandler> {
    let ports = Arc::clone(ports);
    vec![JobHandler::new(move |job: GradeSubmission, state| {
        let ports = Arc::clone(&ports);
        async move { service::grade(&state, &ports, job.submission).await }
    })]
}

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::PgTransaction;
use studio_db::jobs::{JobId, NewJob};
use studio_db::store;
use studio_plugin::events::teaching::{SET_UP_GRADING_JOB, SetUpGrading};
use studio_plugin::{Job, JobHandler};
use time::OffsetDateTime;

use crate::GradingPorts;
use crate::domain::SubmissionId;
use crate::error::Error;
use crate::service;

const LONGEST_ATTEMPT: Duration = Duration::from_secs(20 * 60);

#[derive(Serialize, Deserialize)]
pub struct GradeSubmission {
    pub submission: SubmissionId,
}

impl Job for GradeSubmission {
    const KIND: &'static str = "grading.grade";
    const MAX_ATTEMPTS: NonZeroU32 = NonZeroU32::MIN.saturating_add(19);
}

#[derive(Serialize, Deserialize)]
struct SetUpLab(SetUpGrading);

impl Job for SetUpLab {
    const KIND: &'static str = SET_UP_GRADING_JOB;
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
    let at_once = ports.runner.at_once();
    let blobs = Arc::clone(ports);
    let set_up = JobHandler::new(move |job: SetUpLab, state| {
        let ports = Arc::clone(&blobs);
        async move { service::set_up(&state, &ports, job.0).await }
    });
    let ports = Arc::clone(ports);
    let grade = JobHandler::new(move |job: GradeSubmission, state| {
        let ports = Arc::clone(&ports);
        async move { service::grade(&state, &ports, job.submission).await }
    })
    .on_last_failure(|job: GradeSubmission, state| async move {
        service::could_not_grade(&state, job.submission).await
    })
    .at_most(at_once)
    .within(LONGEST_ATTEMPT);
    vec![grade, set_up]
}

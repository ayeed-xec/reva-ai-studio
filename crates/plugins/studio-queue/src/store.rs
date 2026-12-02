use serde::Serialize;
use serde_json::Value;
use sqlx::PgExecutor;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{ApprovedWindow, Change, JobState, WindowState};
use crate::spec::JobId;

const ONE_LIVE_JOB_PER_FOLDER: &str = "queue_jobs_one_live_per_folder_idx";

pub(crate) struct NewJob<'a> {
    pub(crate) id: JobId,
    pub(crate) owner: Uuid,
    pub(crate) name: &'a str,
    pub(crate) image: &'a str,
    pub(crate) command: &'a [String],
    pub(crate) gpu_shares: i32,
    pub(crate) max_run_hours: i32,
    pub(crate) checkpoint_dir: &'a str,
    pub(crate) namespace: &'a str,
    pub(crate) job_spec: &'a Value,
    pub(crate) queued_at: OffsetDateTime,
}

pub(crate) struct TrackedJob {
    pub(crate) id: JobId,
    pub(crate) image: String,
    pub(crate) command: Vec<String>,
    pub(crate) gpu_shares: i32,
    pub(crate) max_run_hours: i32,
    pub(crate) checkpoint_dir: String,
    pub(crate) namespace: String,
    pub(crate) attempt: i32,
    pub(crate) state: JobState,
}

pub(crate) struct JobRow {
    pub(crate) id: JobId,
    pub(crate) name: String,
    pub(crate) image: String,
    pub(crate) command: Vec<String>,
    pub(crate) gpu_shares: i32,
    pub(crate) max_run_hours: i32,
    pub(crate) checkpoint_dir: String,
    pub(crate) attempt: i32,
    pub(crate) state: JobState,
    pub(crate) outcome: Option<String>,
    pub(crate) queued_at: OffsetDateTime,
    pub(crate) started_at: Option<OffsetDateTime>,
    pub(crate) finished_at: Option<OffsetDateTime>,
    pub(crate) ahead: Option<i64>,
}

#[derive(Serialize)]
pub(crate) struct WindowRow {
    pub(crate) id: Uuid,
    #[serde(skip)]
    pub(crate) requester_id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) ends_at: OffsetDateTime,
    pub(crate) gpu_shares: i32,
    pub(crate) reason: String,
    pub(crate) state: WindowState,
    #[serde(with = "time::serde::rfc3339::option")]
    pub(crate) decided_at: Option<OffsetDateTime>,
}

pub(crate) struct NewWindow<'a> {
    pub(crate) id: Uuid,
    pub(crate) requester: Uuid,
    pub(crate) starts_at: OffsetDateTime,
    pub(crate) ends_at: OffsetDateTime,
    pub(crate) gpu_shares: i32,
    pub(crate) reason: &'a str,
    pub(crate) created_at: OffsetDateTime,
}

pub(crate) async fn insert_job(
    executor: impl PgExecutor<'_>,
    job: &NewJob<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO queue_jobs (id, owner_id, name, image, command, gpu_shares, max_run_hours,
                                 checkpoint_dir, namespace, attempt, job_spec, state, queued_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 1, $10, 'waiting', $11)",
        job.id.as_uuid(),
        job.owner,
        job.name,
        job.image,
        job.command,
        job.gpu_shares,
        job.max_run_hours,
        job.checkpoint_dir,
        job.namespace,
        Json(job.job_spec) as _,
        job.queued_at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) fn is_folder_in_use(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.constraint())
        == Some(ONE_LIVE_JOB_PER_FOLDER)
}

pub(crate) async fn requeue(
    executor: impl PgExecutor<'_>,
    job: &TrackedJob,
    job_spec: &Value,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let updated = sqlx::query!(
        "UPDATE queue_jobs
         SET state = 'waiting', attempt = attempt + 1, job_spec = $3, outcome = NULL,
             queued_at = $4, started_at = NULL, finished_at = NULL, updated_at = $4
         WHERE id = $1 AND attempt = $2 AND state IN ('failed', 'stopped')",
        job.id.as_uuid(),
        job.attempt,
        Json(job_spec) as _,
        now,
    )
    .execute(executor)
    .await?;
    Ok(updated.rows_affected() == 1)
}

pub(crate) async fn tracked_job(
    executor: impl PgExecutor<'_>,
    id: JobId,
    owner: Uuid,
) -> Result<Option<TrackedJob>, sqlx::Error> {
    sqlx::query_as!(
        TrackedJob,
        r#"SELECT id AS "id: JobId", image, command, gpu_shares, max_run_hours, checkpoint_dir,
                  namespace, attempt, state AS "state: JobState"
           FROM queue_jobs WHERE id = $1 AND owner_id = $2"#,
        id.as_uuid(),
        owner,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn live_jobs_of(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Vec<TrackedJob>, sqlx::Error> {
    sqlx::query_as!(
        TrackedJob,
        r#"SELECT id AS "id: JobId", image, command, gpu_shares, max_run_hours, checkpoint_dir,
                  namespace, attempt, state AS "state: JobState"
           FROM queue_jobs WHERE owner_id = $1 AND state IN ('waiting', 'running')"#,
        owner,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn jobs_of(
    executor: impl PgExecutor<'_>,
    owner: Uuid,
) -> Result<Vec<JobRow>, sqlx::Error> {
    sqlx::query_as!(
        JobRow,
        r#"SELECT job.id AS "id: JobId", job.name, job.image, job.command, job.gpu_shares,
                  job.max_run_hours, job.checkpoint_dir, job.attempt,
                  job.state AS "state: JobState", job.outcome, job.queued_at, job.started_at,
                  job.finished_at,
                  (SELECT count(*) FROM queue_jobs AS earlier
                   WHERE earlier.state = 'waiting' AND earlier.queued_at < job.queued_at) AS ahead
           FROM queue_jobs AS job WHERE job.owner_id = $1
           ORDER BY job.queued_at DESC, job.id DESC LIMIT 100"#,
        owner,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn transition(
    executor: impl PgExecutor<'_>,
    id: JobId,
    from: JobState,
    change: &Change,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let finished_at = (!change.state.is_live()).then_some(now);
    let updated = sqlx::query!(
        "UPDATE queue_jobs
         SET state = $3, outcome = $4, finished_at = $5, updated_at = $6,
             started_at = CASE WHEN $3 = 'running'::queue_job_state
                               THEN COALESCE(started_at, $6) ELSE started_at END
         WHERE id = $1 AND state = $2",
        id.as_uuid(),
        from as JobState,
        change.state as JobState,
        change.outcome,
        finished_at,
        now,
    )
    .execute(executor)
    .await?;
    Ok(updated.rows_affected() == 1)
}

pub(crate) async fn approved_windows(
    executor: impl PgExecutor<'_>,
    requester: Uuid,
    now: OffsetDateTime,
) -> Result<Vec<ApprovedWindow>, sqlx::Error> {
    sqlx::query_as!(
        ApprovedWindow,
        "SELECT starts_at, ends_at, gpu_shares FROM queue_windows
         WHERE requester_id = $1 AND state = 'approved' AND ends_at > $2",
        requester,
        now,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn insert_window(
    executor: impl PgExecutor<'_>,
    window: &NewWindow<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO queue_windows (id, requester_id, starts_at, ends_at, gpu_shares, reason,
                                    state, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, 'requested', $7)",
        window.id,
        window.requester,
        window.starts_at,
        window.ends_at,
        window.gpu_shares,
        window.reason,
        window.created_at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn windows_of(
    executor: impl PgExecutor<'_>,
    requester: Uuid,
    now: OffsetDateTime,
) -> Result<Vec<WindowRow>, sqlx::Error> {
    sqlx::query_as!(
        WindowRow,
        r#"SELECT id, requester_id, starts_at, ends_at, gpu_shares, reason,
                  state AS "state: WindowState", decided_at
           FROM queue_windows
           WHERE requester_id = $1 AND ends_at > $2
           ORDER BY starts_at"#,
        requester,
        now,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn requested_windows(
    executor: impl PgExecutor<'_>,
    now: OffsetDateTime,
) -> Result<Vec<WindowRow>, sqlx::Error> {
    sqlx::query_as!(
        WindowRow,
        r#"SELECT id, requester_id, starts_at, ends_at, gpu_shares, reason,
                  state AS "state: WindowState", decided_at
           FROM queue_windows
           WHERE state = 'requested' AND ends_at > $1
           ORDER BY starts_at"#,
        now,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn decide_window(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    decision: WindowState,
    decided_by: Uuid,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let updated = sqlx::query!(
        "UPDATE queue_windows SET state = $2, decided_by = $3, decided_at = $4
         WHERE id = $1 AND state = 'requested'",
        id,
        decision as WindowState,
        decided_by,
        now,
    )
    .execute(executor)
    .await?;
    Ok(updated.rows_affected() == 1)
}

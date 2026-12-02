use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;

use crate::DbError;
use crate::audit::{AuditEvent, AuditId, NewAuditEvent};
use crate::jobs::{ClaimedJob, JobId, JobRecord, JobState, NewJob};

pub async fn ping(executor: impl PgExecutor<'_>) -> Result<(), DbError> {
    sqlx::query_scalar!("SELECT 1 AS one")
        .fetch_one(executor)
        .await?;
    Ok(())
}

pub async fn begin_audit(
    executor: impl PgExecutor<'_>,
    event: &NewAuditEvent<'_>,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO audit_events (id, request_id, actor_id, method, path, plugin, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $7)",
        event.id as AuditId,
        event.request_id,
        event.actor,
        event.method,
        event.path,
        event.plugin,
        event.at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn finish_audit(
    executor: impl PgExecutor<'_>,
    id: AuditId,
    status: u16,
    at: OffsetDateTime,
) -> Result<(), DbError> {
    let status = i16::try_from(status).map_err(|_| DbError::OutOfRange { column: "status" })?;
    sqlx::query!(
        "UPDATE audit_events SET status = $2, updated_at = $3 WHERE id = $1",
        id as AuditId,
        status,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn audit_by_request(
    executor: impl PgExecutor<'_>,
    request_id: &str,
) -> Result<Vec<AuditEvent>, DbError> {
    let rows = sqlx::query!(
        r#"SELECT id AS "id: AuditId", request_id, actor_id, method, path, plugin, status, created_at
           FROM audit_events WHERE request_id = $1 ORDER BY created_at"#,
        request_id,
    )
    .fetch_all(executor)
    .await?;
    rows.into_iter()
        .map(|row| {
            let status = row
                .status
                .map(u16::try_from)
                .transpose()
                .map_err(|_| DbError::OutOfRange { column: "status" })?;
            Ok(AuditEvent {
                id: row.id,
                request_id: row.request_id,
                actor: row.actor_id,
                method: row.method,
                path: row.path,
                plugin: row.plugin,
                status,
                created_at: row.created_at,
            })
        })
        .collect()
}

pub async fn enqueue_job(
    executor: impl PgExecutor<'_>,
    job: &NewJob<'_>,
) -> Result<JobId, DbError> {
    let max_attempts = i32::try_from(job.max_attempts.get()).map_err(|_| DbError::OutOfRange {
        column: "max_attempts",
    })?;
    let id = sqlx::query_scalar!(
        r#"WITH inserted AS (
               INSERT INTO jobs (id, kind, idempotency_key, payload, max_attempts, run_at, created_at, updated_at)
               VALUES ($1, $2, $3, $4, $5, $6, $6, $6)
               ON CONFLICT (kind, idempotency_key) DO NOTHING
               RETURNING id
           )
           SELECT id AS "id!: JobId" FROM inserted
           UNION ALL
           SELECT id FROM jobs WHERE kind = $2 AND idempotency_key = $3
           LIMIT 1"#,
        job.id as JobId,
        job.kind,
        job.idempotency_key,
        job.payload,
        max_attempts,
        job.run_at,
    )
    .fetch_optional(executor)
    .await?;
    id.ok_or_else(|| DbError::EnqueueRace {
        kind: job.kind.to_owned(),
        key: job.idempotency_key.to_owned(),
    })
}

pub async fn claim_job(
    executor: impl PgExecutor<'_>,
    kinds: &[String],
    now: OffsetDateTime,
    lease_until: OffsetDateTime,
) -> Result<Option<ClaimedJob>, DbError> {
    let row = sqlx::query!(
        r#"UPDATE jobs
           SET state = 'running', attempts = attempts + 1, locked_until = $3, updated_at = $2
           WHERE id = (
               SELECT id FROM jobs
               WHERE kind = ANY($1)
                 AND ((state = 'queued' AND run_at <= $2) OR (state = 'running' AND locked_until <= $2))
               ORDER BY run_at
               LIMIT 1
               FOR UPDATE SKIP LOCKED
           )
           RETURNING id AS "id: JobId", kind, payload, attempts, max_attempts, run_at"#,
        kinds,
        now,
        lease_until,
    )
    .fetch_optional(executor)
    .await?;
    row.map(|row| {
        Ok(ClaimedJob {
            id: row.id,
            kind: row.kind,
            payload: row.payload,
            attempts: u32::try_from(row.attempts)
                .map_err(|_| DbError::OutOfRange { column: "attempts" })?,
            max_attempts: u32::try_from(row.max_attempts).map_err(|_| DbError::OutOfRange {
                column: "max_attempts",
            })?,
            run_at: row.run_at,
        })
    })
    .transpose()
}

pub async fn complete_job(
    executor: impl PgExecutor<'_>,
    id: JobId,
    now: OffsetDateTime,
) -> Result<(), DbError> {
    sqlx::query!(
        "UPDATE jobs SET state = 'succeeded', locked_until = NULL, last_error = NULL, updated_at = $2
         WHERE id = $1",
        id as JobId,
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn retry_job(
    executor: impl PgExecutor<'_>,
    id: JobId,
    error: &str,
    run_at: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<(), DbError> {
    sqlx::query!(
        "UPDATE jobs SET state = 'queued', run_at = $3, locked_until = NULL, last_error = $2, updated_at = $4
         WHERE id = $1",
        id as JobId,
        error,
        run_at,
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn fail_job(
    executor: impl PgExecutor<'_>,
    id: JobId,
    error: &str,
    now: OffsetDateTime,
) -> Result<(), DbError> {
    sqlx::query!(
        "UPDATE jobs SET state = 'failed', locked_until = NULL, last_error = $2, updated_at = $3
         WHERE id = $1",
        id as JobId,
        error,
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn queued_jobs(executor: impl PgExecutor<'_>) -> Result<i64, DbError> {
    let count =
        sqlx::query_scalar!(r#"SELECT count(*) AS "count!" FROM jobs WHERE state = 'queued'"#)
            .fetch_one(executor)
            .await?;
    Ok(count)
}

pub async fn job(executor: impl PgExecutor<'_>, id: JobId) -> Result<Option<JobRecord>, DbError> {
    let row = sqlx::query!(
        r#"SELECT id AS "id: JobId", kind, state AS "state: JobState", attempts, last_error
           FROM jobs WHERE id = $1"#,
        id as JobId,
    )
    .fetch_optional(executor)
    .await?;
    row.map(|row| {
        Ok(JobRecord {
            id: row.id,
            kind: row.kind,
            state: row.state,
            attempts: u32::try_from(row.attempts)
                .map_err(|_| DbError::OutOfRange { column: "attempts" })?,
            last_error: row.last_error,
        })
    })
    .transpose()
}

pub(crate) async fn create_database(
    connection: &mut PgConnection,
    name: &str,
) -> Result<(), DbError> {
    sqlx::query(&format!(r#"CREATE DATABASE "{name}""#))
        .execute(connection)
        .await?;
    Ok(())
}

pub(crate) async fn drop_database(
    connection: &mut PgConnection,
    name: &str,
) -> Result<(), DbError> {
    sqlx::query(&format!(r#"DROP DATABASE IF EXISTS "{name}" WITH (FORCE)"#))
        .execute(connection)
        .await?;
    Ok(())
}

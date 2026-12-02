use serde_json::Value;
use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::actions::{Outcome, Risk};

const CLUSTER_LOCK: i64 = 0x636c_7573_7465_726f;
const HISTORY_LENGTH: i64 = 100;
const RUNS_SHOWN: i64 = 50;

pub(crate) struct ActionRow {
    pub(crate) id: Uuid,
    pub(crate) actor: Uuid,
    pub(crate) kind: String,
    pub(crate) target: String,
    pub(crate) reason: String,
    pub(crate) risk: Risk,
    pub(crate) before: Value,
    pub(crate) after: Value,
    pub(crate) outcome: Outcome,
    pub(crate) detail: String,
    pub(crate) created_at: OffsetDateTime,
}

pub(crate) struct RunRow {
    pub(crate) id: Uuid,
    pub(crate) runbook: String,
    pub(crate) subject: String,
    pub(crate) reason: String,
    pub(crate) started_by: Uuid,
    pub(crate) steps_done: i16,
    pub(crate) step_count: i16,
    pub(crate) updated_by: Uuid,
    pub(crate) created_at: OffsetDateTime,
    pub(crate) updated_at: OffsetDateTime,
}

pub(crate) async fn take_cluster_lock(connection: &mut PgConnection) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT pg_try_advisory_xact_lock($1) AS "taken!""#,
        CLUSTER_LOCK
    )
    .fetch_one(connection)
    .await
}

pub(crate) async fn record_action(
    executor: impl PgExecutor<'_>,
    row: &ActionRow,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO clusterops_actions
             (id, actor, kind, target, reason, risk, before, after, outcome, detail, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        row.id,
        row.actor,
        row.kind,
        row.target,
        row.reason,
        row.risk as Risk,
        row.before,
        row.after,
        row.outcome as Outcome,
        row.detail,
        row.created_at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn recent_actions(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<ActionRow>, sqlx::Error> {
    sqlx::query_as!(
        ActionRow,
        r#"SELECT id, actor, kind, target, reason, risk AS "risk: Risk", before, after,
                  outcome AS "outcome: Outcome", detail, created_at
           FROM clusterops_actions
           ORDER BY created_at DESC, id DESC
           LIMIT $1"#,
        HISTORY_LENGTH,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn start_run(
    executor: impl PgExecutor<'_>,
    row: &RunRow,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO clusterops_runbook_runs
             (id, runbook, subject, reason, started_by, steps_done, step_count, updated_by,
              created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        row.id,
        row.runbook,
        row.subject,
        row.reason,
        row.started_by,
        row.steps_done,
        row.step_count,
        row.updated_by,
        row.created_at,
        row.updated_at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn runs(executor: impl PgExecutor<'_>) -> Result<Vec<RunRow>, sqlx::Error> {
    sqlx::query_as!(
        RunRow,
        "SELECT id, runbook, subject, reason, started_by, steps_done, step_count, updated_by,
                created_at, updated_at
         FROM clusterops_runbook_runs
         ORDER BY created_at DESC, id DESC
         LIMIT $1",
        RUNS_SHOWN,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn run_for_update(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<RunRow>, sqlx::Error> {
    sqlx::query_as!(
        RunRow,
        "SELECT id, runbook, subject, reason, started_by, steps_done, step_count, updated_by,
                created_at, updated_at
         FROM clusterops_runbook_runs
         WHERE id = $1
         FOR UPDATE",
        id,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn mark_step_done(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    by: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE clusterops_runbook_runs
         SET steps_done = steps_done + 1, updated_by = $2, updated_at = $3
         WHERE id = $1 AND steps_done < step_count",
        id,
        by,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

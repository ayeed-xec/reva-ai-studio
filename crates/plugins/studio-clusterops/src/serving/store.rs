use serde_json::Value;
use sqlx::PgExecutor;
use time::OffsetDateTime;
use uuid::Uuid;

use super::ChangeKind;

const CHANGES_SHOWN: i64 = 20;

pub(crate) struct ChangeRow {
    pub(crate) id: Uuid,
    pub(crate) kind: ChangeKind,
    pub(crate) tier: String,
    pub(crate) engine: String,
    pub(crate) wanted: Value,
    pub(crate) previous: Value,
    pub(crate) reason: String,
    pub(crate) steps_done: i16,
    pub(crate) step_count: i16,
    pub(crate) stopped: Option<String>,
    pub(crate) rolled_back: bool,
    pub(crate) started_by: Uuid,
    pub(crate) updated_by: Uuid,
    pub(crate) created_at: OffsetDateTime,
    pub(crate) updated_at: OffsetDateTime,
}

pub(crate) async fn open_change(
    executor: impl PgExecutor<'_>,
    tier: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT id FROM clusterops_serving_changes WHERE tier = $1 AND steps_done < step_count",
        tier,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn insert_change(
    executor: impl PgExecutor<'_>,
    row: &ChangeRow,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO clusterops_serving_changes
             (id, kind, tier, engine, wanted, previous, reason, steps_done, step_count, stopped,
              rolled_back, started_by, updated_by, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)",
        row.id,
        row.kind as ChangeKind,
        row.tier,
        row.engine,
        row.wanted,
        row.previous,
        row.reason,
        row.steps_done,
        row.step_count,
        row.stopped,
        row.rolled_back,
        row.started_by,
        row.updated_by,
        row.created_at,
        row.updated_at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn change_for_update(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<ChangeRow>, sqlx::Error> {
    sqlx::query_as!(
        ChangeRow,
        r#"SELECT id, kind AS "kind: ChangeKind", tier, engine, wanted, previous, reason, steps_done,
                  step_count, stopped, rolled_back, started_by, updated_by, created_at, updated_at
           FROM clusterops_serving_changes
           WHERE id = $1
           FOR UPDATE"#,
        id,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn save_change(
    executor: impl PgExecutor<'_>,
    row: &ChangeRow,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE clusterops_serving_changes
         SET kind = $2, wanted = $3, previous = $4, steps_done = $5, step_count = $6,
             stopped = $7, rolled_back = $8, updated_by = $9, updated_at = $10
         WHERE id = $1",
        row.id,
        row.kind as ChangeKind,
        row.wanted,
        row.previous,
        row.steps_done,
        row.step_count,
        row.stopped,
        row.rolled_back,
        row.updated_by,
        row.updated_at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn recent_changes(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<ChangeRow>, sqlx::Error> {
    sqlx::query_as!(
        ChangeRow,
        r#"SELECT id, kind AS "kind: ChangeKind", tier, engine, wanted, previous, reason, steps_done,
                  step_count, stopped, rolled_back, started_by, updated_by, created_at, updated_at
           FROM clusterops_serving_changes
           ORDER BY created_at DESC, id DESC
           LIMIT $1"#,
        CHANGES_SHOWN,
    )
    .fetch_all(executor)
    .await
}

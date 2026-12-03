use serde::Serialize;
use serde_json::Value;
use sqlx::{PgExecutor, Row};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Saved {
    #[serde(with = "time::serde::rfc3339")]
    pub saved_at: OffsetDateTime,
    pub saved_by: String,
}

pub(crate) async fn saved(
    executor: impl PgExecutor<'_>,
    name: &str,
) -> Result<Option<(Value, Saved)>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT s.value, s.saved_at, u.display_name FROM studio_settings s \
         JOIN users u ON u.id = s.saved_by WHERE s.name = $1",
    )
    .bind(name)
    .fetch_optional(executor)
    .await?;
    row.map(|row| {
        Ok((
            row.try_get("value")?,
            Saved {
                saved_at: row.try_get("saved_at")?,
                saved_by: row.try_get("display_name")?,
            },
        ))
    })
    .transpose()
}

pub(crate) async fn save(
    executor: impl PgExecutor<'_>,
    name: &str,
    value: &Value,
    by: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO studio_settings (name, value, saved_at, saved_by) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (name) DO UPDATE \
         SET value = EXCLUDED.value, saved_at = EXCLUDED.saved_at, saved_by = EXCLUDED.saved_by",
    )
    .bind(name)
    .bind(value)
    .bind(now)
    .bind(by)
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) struct FeatureChange<'a> {
    pub(crate) feature: &'a str,
    pub(crate) field: &'a str,
    pub(crate) before: &'a Value,
    pub(crate) after: &'a Value,
}

pub(crate) async fn record_change(
    executor: impl PgExecutor<'_>,
    change: &FeatureChange<'_>,
    by: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO studio_feature_changes (id, feature, field, before, after, changed_at, changed_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(Uuid::now_v7())
    .bind(change.feature)
    .bind(change.field)
    .bind(change.before)
    .bind(change.after)
    .bind(now)
    .bind(by)
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn waiting_jobs(
    executor: impl PgExecutor<'_>,
    kinds: &[String],
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM jobs WHERE kind = ANY($1) AND state IN ('queued', 'running')",
    )
    .bind(kinds)
    .fetch_one(executor)
    .await
}

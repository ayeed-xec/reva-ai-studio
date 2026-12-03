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

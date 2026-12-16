use serde_json::Value;
use sqlx::PgExecutor;

pub(crate) async fn settings(
    executor: impl PgExecutor<'_>,
    name: &str,
) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar("SELECT value FROM studio_settings WHERE name = $1")
        .bind(name)
        .fetch_optional(executor)
        .await
}

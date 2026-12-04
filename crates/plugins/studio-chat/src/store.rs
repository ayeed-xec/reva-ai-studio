use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

pub(crate) async fn prompt(pool: &PgPool, name: &str) -> Result<String, sqlx::Error> {
    sqlx::query_scalar("SELECT body FROM chat_prompts WHERE name = $1")
        .bind(name)
        .fetch_one(pool)
        .await
}

pub(crate) async fn strictness(
    pool: &PgPool,
    batches: &[Uuid],
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT strictness FROM chat_batch_tutoring WHERE batch_id = ANY($1)")
        .bind(batches)
        .fetch_all(pool)
        .await
}

pub(crate) async fn set_strictness(
    pool: &PgPool,
    batch: Uuid,
    strictness: &str,
    by: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO chat_batch_tutoring (batch_id, strictness, set_by, set_at) \
         VALUES ($1, $2, $3, $4) ON CONFLICT (batch_id) DO UPDATE \
         SET strictness = EXCLUDED.strictness, set_by = EXCLUDED.set_by, set_at = EXCLUDED.set_at",
    )
    .bind(batch)
    .bind(strictness)
    .bind(by)
    .bind(at)
    .execute(pool)
    .await
    .map(|_| ())
}

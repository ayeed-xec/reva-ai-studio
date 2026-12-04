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

pub(crate) struct NewAttachment<'a> {
    pub(crate) id: Uuid,
    pub(crate) user: Uuid,
    pub(crate) name: &'a str,
    pub(crate) kind: &'a str,
    pub(crate) size: i64,
    pub(crate) blob_key: &'a str,
    pub(crate) at: OffsetDateTime,
}

#[derive(sqlx::FromRow)]
pub(crate) struct AttachmentRow {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) blob_key: String,
}

pub(crate) async fn add_attachment(
    pool: &PgPool,
    attachment: NewAttachment<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO chat_attachments (id, user_id, name, kind, size_bytes, blob_key, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(attachment.id)
    .bind(attachment.user)
    .bind(attachment.name)
    .bind(attachment.kind)
    .bind(attachment.size)
    .bind(attachment.blob_key)
    .bind(attachment.at)
    .execute(pool)
    .await
    .map(|_| ())
}

pub(crate) async fn attachments(
    pool: &PgPool,
    user: Uuid,
    ids: &[Uuid],
    since: OffsetDateTime,
) -> Result<Vec<AttachmentRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, kind, blob_key FROM chat_attachments \
         WHERE user_id = $1 AND id = ANY($2) AND created_at > $3",
    )
    .bind(user)
    .bind(ids)
    .bind(since)
    .fetch_all(pool)
    .await
}

pub(crate) async fn expire_attachments(
    pool: &PgPool,
    before: OffsetDateTime,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "DELETE FROM chat_attachments WHERE id IN \
         (SELECT id FROM chat_attachments WHERE created_at <= $1 ORDER BY created_at LIMIT 100) \
         RETURNING blob_key",
    )
    .bind(before)
    .fetch_all(pool)
    .await
}

use serde_json::Value;
use sqlx::PgExecutor;
use time::OffsetDateTime;
use uuid::Uuid;

const UPLOADS_SHOWN: i64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "clusterops_copy_state", rename_all = "snake_case")]
pub(crate) enum CopyState {
    Waiting,
    Sending,
    Done,
    Failed,
}

pub(crate) struct UploadRow {
    pub(crate) id: Uuid,
    pub(crate) folder: String,
    pub(crate) files: Value,
    pub(crate) total_bytes: i64,
    pub(crate) created_by: Uuid,
    pub(crate) created_at: OffsetDateTime,
}

pub(crate) struct CopyRow {
    pub(crate) id: Uuid,
    pub(crate) upload_id: Uuid,
    pub(crate) server: String,
    pub(crate) job: String,
    pub(crate) ticket: String,
    pub(crate) sent_bytes: i64,
    pub(crate) state: CopyState,
    pub(crate) note: String,
    pub(crate) rounds: i32,
}

pub(crate) async fn insert_upload(
    executor: impl PgExecutor<'_>,
    row: &UploadRow,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO clusterops_model_uploads
             (id, folder, files, total_bytes, created_by, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $6)",
        row.id,
        row.folder,
        row.files,
        row.total_bytes,
        row.created_by,
        row.created_at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn upload(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<UploadRow>, sqlx::Error> {
    sqlx::query_as!(
        UploadRow,
        "SELECT id, folder, files, total_bytes, created_by, created_at
         FROM clusterops_model_uploads
         WHERE id = $1",
        id,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn uploads(executor: impl PgExecutor<'_>) -> Result<Vec<UploadRow>, sqlx::Error> {
    sqlx::query_as!(
        UploadRow,
        "SELECT id, folder, files, total_bytes, created_by, created_at
         FROM clusterops_model_uploads
         ORDER BY created_at DESC, id DESC
         LIMIT $1",
        UPLOADS_SHOWN,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn touch_upload(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE clusterops_model_uploads SET updated_at = $2 WHERE id = $1",
        id,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn delete_upload(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    Ok(
        sqlx::query!("DELETE FROM clusterops_model_uploads WHERE id = $1", id)
            .execute(executor)
            .await?
            .rows_affected()
            > 0,
    )
}

pub(crate) async fn insert_copy(
    executor: impl PgExecutor<'_>,
    row: &CopyRow,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO clusterops_model_copies
             (id, upload_id, server, job, ticket, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $6)
         ON CONFLICT (upload_id, server) DO UPDATE
         SET id = EXCLUDED.id, job = EXCLUDED.job, ticket = EXCLUDED.ticket, sent_bytes = 0,
             state = 'waiting', note = '', rounds = 0, updated_at = EXCLUDED.updated_at",
        row.id,
        row.upload_id,
        row.server,
        row.job,
        row.ticket,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn copies_of(
    executor: impl PgExecutor<'_>,
    upload: Uuid,
) -> Result<Vec<CopyRow>, sqlx::Error> {
    sqlx::query_as!(
        CopyRow,
        r#"SELECT id, upload_id, server, job, ticket, sent_bytes,
                  state AS "state: CopyState", note, rounds
           FROM clusterops_model_copies
           WHERE upload_id = $1
           ORDER BY server"#,
        upload,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn copy(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<CopyRow>, sqlx::Error> {
    sqlx::query_as!(
        CopyRow,
        r#"SELECT id, upload_id, server, job, ticket, sent_bytes,
                  state AS "state: CopyState", note, rounds
           FROM clusterops_model_copies
           WHERE id = $1"#,
        id,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn save_copy(
    executor: impl PgExecutor<'_>,
    row: &CopyRow,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE clusterops_model_copies
         SET sent_bytes = $2, state = $3, note = $4, rounds = $5, updated_at = $6
         WHERE id = $1",
        row.id,
        row.sent_bytes,
        row.state as CopyState,
        row.note,
        row.rounds,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

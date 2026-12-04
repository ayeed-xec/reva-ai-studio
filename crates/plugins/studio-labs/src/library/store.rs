use serde::Serialize;
use sqlx::types::Json;
use sqlx::{PgConnection, PgExecutor};
use studio_plugin::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::library::manifest::{LibraryManifest, Status};

pub(crate) struct VersionRow {
    pub library_id: String,
    pub version: i32,
    pub status: Status,
    pub manifest: Json<LibraryManifest>,
    pub hidden: bool,
    pub starter_sha256: Option<String>,
    pub solution_sha256: Option<String>,
    pub checks_sha256: Option<String>,
    pub created_at: OffsetDateTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "labs_library_change", rename_all = "snake_case")]
pub enum ChangeKind {
    Upload,
    Edit,
    Restore,
}

pub(crate) struct HistoryRow {
    pub version: i32,
    pub change: ChangeKind,
    pub created_by: Uuid,
    pub restored_from: Option<i32>,
    pub file_name: Option<String>,
    pub manifest: Json<LibraryManifest>,
    pub starter_sha256: Option<String>,
    pub solution_sha256: Option<String>,
    pub checks_sha256: Option<String>,
    pub created_at: OffsetDateTime,
}

pub(crate) struct VisibilityRow {
    pub hidden: bool,
    pub changed_by: Uuid,
    pub created_at: OffsetDateTime,
}

pub(crate) struct StoredVersion {
    pub version: i32,
    pub content_sha256: String,
}

pub(crate) struct NewVersion<'a> {
    pub library_id: &'a str,
    pub version: i32,
    pub status: Status,
    pub manifest: &'a LibraryManifest,
    pub starter_sha256: Option<String>,
    pub solution_sha256: Option<String>,
    pub checks_sha256: Option<String>,
    pub content_sha256: String,
    pub change: ChangeKind,
    pub created_by: UserId,
    pub upload: Option<Uuid>,
    pub restored_from: Option<i32>,
    pub at: OffsetDateTime,
}

pub(crate) struct NewUpload<'a> {
    pub id: Uuid,
    pub file_name: &'a str,
    pub uploaded_by: UserId,
    pub added: i32,
    pub unchanged: i32,
    pub at: OffsetDateTime,
}

pub(crate) struct UploadRow {
    pub id: Uuid,
    pub file_name: String,
    pub uploaded_by: Uuid,
    pub created_at: OffsetDateTime,
    pub added: i32,
    pub unchanged: i32,
}

pub(crate) async fn latest_versions(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<VersionRow>, sqlx::Error> {
    sqlx::query_as!(
        VersionRow,
        r#"SELECT DISTINCT ON (v.library_id)
                  v.library_id, v.version, v.status AS "status: Status",
                  v.manifest AS "manifest: Json<LibraryManifest>", l.hidden,
                  v.starter_sha256, v.solution_sha256, v.checks_sha256, v.created_at
           FROM labs_library_versions v
           JOIN labs_library_labs l ON l.id = v.library_id
           ORDER BY v.library_id, v.version DESC"#,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn find_version(
    executor: impl PgExecutor<'_>,
    library_id: &str,
    version: i32,
) -> Result<Option<VersionRow>, sqlx::Error> {
    sqlx::query_as!(
        VersionRow,
        r#"SELECT v.library_id, v.version, v.status AS "status: Status",
                  v.manifest AS "manifest: Json<LibraryManifest>", l.hidden,
                  v.starter_sha256, v.solution_sha256, v.checks_sha256, v.created_at
           FROM labs_library_versions v
           JOIN labs_library_labs l ON l.id = v.library_id
           WHERE v.library_id = $1 AND v.version = $2"#,
        library_id,
        version,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn version_numbers(
    executor: impl PgExecutor<'_>,
    library_id: &str,
) -> Result<Vec<i32>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT version FROM labs_library_versions WHERE library_id = $1 ORDER BY version",
        library_id,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn serialize_uploads(connection: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query!("LOCK TABLE labs_library_versions IN SHARE ROW EXCLUSIVE MODE")
        .execute(connection)
        .await
        .map(drop)
}

pub(crate) async fn stored_versions(
    executor: impl PgExecutor<'_>,
    library_id: &str,
) -> Result<Vec<StoredVersion>, sqlx::Error> {
    sqlx::query_as!(
        StoredVersion,
        "SELECT version, content_sha256 FROM labs_library_versions WHERE library_id = $1 ORDER BY version",
        library_id,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn insert_upload(
    executor: impl PgExecutor<'_>,
    upload: &NewUpload<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO labs_library_uploads (id, file_name, uploaded_by, added, unchanged, created_at)
         VALUES ($1, $2, $3, $4, $5, $6)",
        upload.id,
        upload.file_name,
        upload.uploaded_by.as_uuid(),
        upload.added,
        upload.unchanged,
        upload.at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn insert_lab(
    executor: impl PgExecutor<'_>,
    library_id: &str,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO labs_library_labs (id, created_at, updated_at) VALUES ($1, $2, $2)
         ON CONFLICT (id) DO UPDATE SET updated_at = excluded.updated_at",
        library_id,
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn insert_version(
    executor: impl PgExecutor<'_>,
    version: &NewVersion<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO labs_library_versions
             (library_id, version, status, title, manifest, starter_sha256, solution_sha256,
              checks_sha256, content_sha256, upload_id, created_at, change, created_by,
              restored_from)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)",
        version.library_id,
        version.version,
        version.status as Status,
        version.manifest.title.trim(),
        Json(version.manifest) as _,
        version.starter_sha256,
        version.solution_sha256,
        version.checks_sha256,
        version.content_sha256,
        version.upload,
        version.at,
        version.change as ChangeKind,
        version.created_by.as_uuid(),
        version.restored_from,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn set_hidden(
    executor: impl PgExecutor<'_>,
    library_id: &str,
    hidden: bool,
    at: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    sqlx::query!(
        "UPDATE labs_library_labs SET hidden = $2, updated_at = $3 WHERE id = $1",
        library_id,
        hidden,
        at,
    )
    .execute(executor)
    .await
    .map(|done| done.rows_affected() > 0)
}

pub(crate) async fn uploads(executor: impl PgExecutor<'_>) -> Result<Vec<UploadRow>, sqlx::Error> {
    sqlx::query_as!(
        UploadRow,
        "SELECT id, file_name, uploaded_by, created_at, added, unchanged
           FROM labs_library_uploads
           ORDER BY created_at DESC, id DESC
           LIMIT 50",
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn history(
    executor: impl PgExecutor<'_>,
    library_id: &str,
) -> Result<Vec<HistoryRow>, sqlx::Error> {
    sqlx::query_as!(
        HistoryRow,
        r#"SELECT v.version, v.change AS "change: ChangeKind", v.created_by, v.restored_from,
                  u.file_name AS "file_name?", v.manifest AS "manifest: Json<LibraryManifest>",
                  v.starter_sha256, v.solution_sha256, v.checks_sha256, v.created_at
           FROM labs_library_versions v
           LEFT JOIN labs_library_uploads u ON u.id = v.upload_id
           WHERE v.library_id = $1
           ORDER BY v.version"#,
        library_id,
    )
    .fetch_all(executor)
    .await
}

pub(crate) async fn insert_visibility(
    executor: impl PgExecutor<'_>,
    library_id: &str,
    hidden: bool,
    changed_by: UserId,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO labs_library_visibility (id, library_id, hidden, changed_by, created_at)
         VALUES ($1, $2, $3, $4, $5)",
        Uuid::now_v7(),
        library_id,
        hidden,
        changed_by.as_uuid(),
        at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn visibility(
    executor: impl PgExecutor<'_>,
    library_id: &str,
) -> Result<Vec<VisibilityRow>, sqlx::Error> {
    sqlx::query_as!(
        VisibilityRow,
        "SELECT hidden, changed_by, created_at FROM labs_library_visibility
         WHERE library_id = $1 ORDER BY created_at, id",
        library_id,
    )
    .fetch_all(executor)
    .await
}

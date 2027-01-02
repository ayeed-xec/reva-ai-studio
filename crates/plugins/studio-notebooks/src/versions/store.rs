use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Kind, Owner, Saved, to_drop};

const COLUMNS: &str = "id, kind, autosave, note, file_name, blob_key, bytes, created_at";

#[derive(sqlx::FromRow)]
pub(crate) struct Version {
    pub id: Uuid,
    pub kind: Kind,
    pub autosave: bool,
    pub note: String,
    pub file_name: String,
    pub blob_key: String,
    pub bytes: i32,
    pub created_at: OffsetDateTime,
}

pub(crate) struct NewVersion<'a> {
    pub id: Uuid,
    pub owner: Owner,
    pub kind: Kind,
    pub autosave: bool,
    pub note: &'a str,
    pub file_name: &'a str,
    pub blob_key: &'a str,
    pub bytes: i32,
    pub digest: &'a str,
    pub at: OffsetDateTime,
}

pub(crate) async fn list(pool: &PgPool, owner: Owner) -> Result<Vec<Version>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM notebooks_versions
         WHERE student_id = $1 AND lab_id = $2
         ORDER BY created_at DESC, id DESC"
    ))
    .bind(owner.student.as_uuid())
    .bind(owner.lab)
    .fetch_all(pool)
    .await
}

pub(crate) async fn find(
    pool: &PgPool,
    owner: Owner,
    id: Uuid,
) -> Result<Option<Version>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM notebooks_versions
         WHERE id = $1 AND student_id = $2 AND lab_id = $3"
    ))
    .bind(id)
    .bind(owner.student.as_uuid())
    .bind(owner.lab)
    .fetch_optional(pool)
    .await
}

pub(crate) async fn newest_if_same(
    pool: &PgPool,
    owner: Owner,
    digest: &str,
) -> Result<Option<Version>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM (
             SELECT * FROM notebooks_versions
             WHERE student_id = $1 AND lab_id = $2
             ORDER BY created_at DESC, id DESC
             LIMIT 1
         ) newest
         WHERE digest = $3"
    ))
    .bind(owner.student.as_uuid())
    .bind(owner.lab)
    .bind(digest)
    .fetch_optional(pool)
    .await
}

pub(crate) async fn keep_by_hand(
    pool: &PgPool,
    id: Uuid,
    note: &str,
) -> Result<Option<Version>, sqlx::Error> {
    sqlx::query_as(&format!(
        "UPDATE notebooks_versions SET autosave = false, note = $2
         WHERE id = $1 RETURNING {COLUMNS}"
    ))
    .bind(id)
    .bind(note)
    .fetch_optional(pool)
    .await
}

pub(crate) async fn insert_and_trim(
    pool: &PgPool,
    new: &NewVersion<'_>,
    keep: usize,
) -> Result<(Version, Vec<String>), sqlx::Error> {
    let mut transaction = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!(
            "notebook-versions/{}/{}",
            new.owner.student.as_uuid(),
            new.owner.lab
        ))
        .execute(&mut *transaction)
        .await?;
    let version: Version = sqlx::query_as(&format!(
        "INSERT INTO notebooks_versions
             (id, lab_id, student_id, kind, autosave, note, file_name, blob_key, bytes, digest, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
         RETURNING {COLUMNS}"
    ))
    .bind(new.id)
    .bind(new.owner.lab)
    .bind(new.owner.student.as_uuid())
    .bind(new.kind)
    .bind(new.autosave)
    .bind(new.note)
    .bind(new.file_name)
    .bind(new.blob_key)
    .bind(new.bytes)
    .bind(new.digest)
    .bind(new.at)
    .fetch_one(&mut *transaction)
    .await?;
    let kept: Vec<Saved> = sqlx::query_as(
        "SELECT id, kind, autosave FROM notebooks_versions
         WHERE student_id = $1 AND lab_id = $2
         ORDER BY created_at, id",
    )
    .bind(new.owner.student.as_uuid())
    .bind(new.owner.lab)
    .fetch_all(&mut *transaction)
    .await?;
    let dropping = to_drop(&kept, version.id, keep);
    let dropped = sqlx::query_scalar!(
        "DELETE FROM notebooks_versions WHERE id = ANY($1) RETURNING blob_key",
        &dropping,
    )
    .fetch_all(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok((version, dropped))
}

pub(crate) struct Kept {
    pub lab: Uuid,
    pub versions: i64,
    pub saved_at: OffsetDateTime,
    pub latest: Uuid,
    pub previous: Option<Uuid>,
}

pub(crate) async fn kept_by(pool: &PgPool, student: Uuid) -> Result<Vec<Kept>, sqlx::Error> {
    let rows: Vec<(Uuid, i64, OffsetDateTime, Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT lab_id, count(*), max(created_at),
                (array_agg(id ORDER BY created_at DESC, id DESC))[1],
                (array_agg(id ORDER BY created_at DESC, id DESC))[2]
         FROM notebooks_versions
         WHERE student_id = $1
         GROUP BY lab_id
         ORDER BY max(created_at) DESC",
    )
    .bind(student)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(lab, versions, saved_at, latest, previous)| Kept {
            lab,
            versions,
            saved_at,
            latest,
            previous,
        })
        .collect())
}

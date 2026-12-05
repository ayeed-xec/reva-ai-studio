use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Kind, Owner, to_drop};

pub(crate) struct Version {
    pub id: Uuid,
    pub kind: Kind,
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
    pub note: &'a str,
    pub file_name: &'a str,
    pub blob_key: &'a str,
    pub bytes: i32,
    pub digest: &'a str,
    pub at: OffsetDateTime,
}

pub(crate) async fn list(pool: &PgPool, owner: Owner) -> Result<Vec<Version>, sqlx::Error> {
    sqlx::query_as!(
        Version,
        r#"SELECT id, kind AS "kind: Kind", note, file_name, blob_key, bytes, created_at
           FROM notebooks_versions
           WHERE student_id = $1 AND lab_id = $2
           ORDER BY created_at DESC, id DESC"#,
        owner.student.as_uuid(),
        owner.lab,
    )
    .fetch_all(pool)
    .await
}

pub(crate) async fn find(
    pool: &PgPool,
    owner: Owner,
    id: Uuid,
) -> Result<Option<Version>, sqlx::Error> {
    sqlx::query_as!(
        Version,
        r#"SELECT id, kind AS "kind: Kind", note, file_name, blob_key, bytes, created_at
           FROM notebooks_versions
           WHERE id = $1 AND student_id = $2 AND lab_id = $3"#,
        id,
        owner.student.as_uuid(),
        owner.lab,
    )
    .fetch_optional(pool)
    .await
}

pub(crate) async fn latest_digest(
    pool: &PgPool,
    owner: Owner,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT digest FROM notebooks_versions
         WHERE student_id = $1 AND lab_id = $2
         ORDER BY created_at DESC, id DESC
         LIMIT 1",
        owner.student.as_uuid(),
        owner.lab,
    )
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
    let version = sqlx::query_as!(
        Version,
        r#"INSERT INTO notebooks_versions
               (id, lab_id, student_id, kind, note, file_name, blob_key, bytes, digest, created_at)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
           RETURNING id, kind AS "kind: Kind", note, file_name, blob_key, bytes, created_at"#,
        new.id,
        new.owner.lab,
        new.owner.student.as_uuid(),
        new.kind as Kind,
        new.note,
        new.file_name,
        new.blob_key,
        new.bytes,
        new.digest,
        new.at,
    )
    .fetch_one(&mut *transaction)
    .await?;
    let kept: Vec<(Uuid, Kind)> = sqlx::query!(
        r#"SELECT id, kind AS "kind: Kind" FROM notebooks_versions
           WHERE student_id = $1 AND lab_id = $2
           ORDER BY created_at, id"#,
        new.owner.student.as_uuid(),
        new.owner.lab,
    )
    .fetch_all(&mut *transaction)
    .await?
    .into_iter()
    .map(|row| (row.id, row.kind))
    .collect();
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

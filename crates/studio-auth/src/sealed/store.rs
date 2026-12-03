use sqlx::PgExecutor;
use time::OffsetDateTime;

use super::Sealed;
use crate::secret::SecretStamp;
use crate::user::UserId;

pub(super) async fn any_sealed(executor: impl PgExecutor<'_>) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM studio_secrets) AS "any!""#)
        .fetch_one(executor)
        .await
}

pub(super) async fn every_sealed(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<(String, Sealed)>, sqlx::Error> {
    let rows = sqlx::query!("SELECT name, nonce, sealed FROM studio_secrets ORDER BY name")
        .fetch_all(executor)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            (
                row.name,
                Sealed {
                    nonce: row.nonce,
                    sealed: row.sealed,
                },
            )
        })
        .collect())
}

pub(super) async fn sealed(
    executor: impl PgExecutor<'_>,
    name: &str,
) -> Result<Option<Sealed>, sqlx::Error> {
    sqlx::query_as!(
        Sealed,
        "SELECT nonce, sealed FROM studio_secrets WHERE name = $1",
        name,
    )
    .fetch_optional(executor)
    .await
}

pub(super) async fn stamp(
    executor: impl PgExecutor<'_>,
    name: &str,
) -> Result<Option<SecretStamp>, sqlx::Error> {
    sqlx::query_as!(
        SecretStamp,
        "SELECT s.set_at, u.display_name AS set_by
         FROM studio_secrets s JOIN users u ON u.id = s.set_by
         WHERE s.name = $1",
        name,
    )
    .fetch_optional(executor)
    .await
}

pub(super) async fn put(
    executor: impl PgExecutor<'_>,
    name: &str,
    sealed: &Sealed,
    by: UserId,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO studio_secrets (name, nonce, sealed, set_at, set_by)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (name) DO UPDATE
         SET nonce = EXCLUDED.nonce, sealed = EXCLUDED.sealed,
             set_at = EXCLUDED.set_at, set_by = EXCLUDED.set_by",
        name,
        sealed.nonce,
        sealed.sealed,
        now,
        by.as_uuid(),
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(super) async fn delete(executor: impl PgExecutor<'_>, name: &str) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM studio_secrets WHERE name = $1", name)
        .execute(executor)
        .await
        .map(drop)
}

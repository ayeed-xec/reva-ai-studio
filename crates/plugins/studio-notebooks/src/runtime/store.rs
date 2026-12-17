use sqlx::PgPool;
use studio_plugin::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use super::day_start;

pub(crate) async fn minutes_used_today(
    pool: &PgPool,
    user: UserId,
    now: OffsetDateTime,
) -> Result<u32, sqlx::Error> {
    let minutes: i64 = sqlx::query_scalar(
        "SELECT COALESCE(CEIL(SUM(EXTRACT(EPOCH FROM \
           LEAST(COALESCE(stopped_at, $3), $3) - GREATEST(started_at, $2))) / 60), 0)::bigint \
         FROM notebooks_gpu_sessions \
         WHERE user_id = $1 AND COALESCE(stopped_at, $3) > $2 AND started_at < $3",
    )
    .bind(user.as_uuid())
    .bind(day_start(now))
    .bind(now)
    .fetch_one(pool)
    .await?;
    Ok(u32::try_from(minutes.max(0)).unwrap_or(u32::MAX))
}

pub(crate) async fn started(
    pool: &PgPool,
    user: UserId,
    lab: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO notebooks_gpu_sessions (id, user_id, lab_id, started_at) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (user_id) WHERE stopped_at IS NULL DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .bind(user.as_uuid())
    .bind(lab)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

pub(crate) async fn stopped(
    pool: &PgPool,
    user: UserId,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE notebooks_gpu_sessions SET stopped_at = GREATEST(started_at, $2) \
         WHERE user_id = $1 AND stopped_at IS NULL",
    )
    .bind(user.as_uuid())
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

pub(crate) async fn open_sessions(pool: &PgPool) -> Result<Vec<(Uuid, Uuid)>, sqlx::Error> {
    sqlx::query_as("SELECT user_id, lab_id FROM notebooks_gpu_sessions WHERE stopped_at IS NULL")
        .fetch_all(pool)
        .await
}

use std::num::NonZeroU32;

use sqlx::PgExecutor;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::GatewayError;

pub struct PersonRow {
    pub user: Uuid,
    pub requests: i64,
    pub here: bool,
}

pub async fn class_answer_length(
    executor: impl PgExecutor<'_>,
    session: Uuid,
) -> Result<Option<NonZeroU32>, GatewayError> {
    sqlx::query!(
        "SELECT completion_tokens FROM gateway_class_answer_lengths WHERE class_session_id = $1",
        session,
    )
    .fetch_optional(executor)
    .await?
    .map(|row| {
        u32::try_from(row.completion_tokens)
            .ok()
            .and_then(NonZeroU32::new)
            .ok_or(GatewayError::StoredValueOutOfRange {
                column: "gateway_class_answer_lengths",
            })
    })
    .transpose()
}

pub async fn save_class_answer_length(
    executor: impl PgExecutor<'_>,
    session: Uuid,
    tokens: NonZeroU32,
) -> Result<(), GatewayError> {
    let tokens = i32::try_from(tokens.get()).map_err(|_| GatewayError::StoredValueOutOfRange {
        column: "gateway_class_answer_lengths",
    })?;
    sqlx::query!(
        "INSERT INTO gateway_class_answer_lengths (class_session_id, completion_tokens)
         VALUES ($1, $2)
         ON CONFLICT (class_session_id)
         DO UPDATE SET completion_tokens = EXCLUDED.completion_tokens, updated_at = now()",
        session,
        tokens,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn delete_class_answer_length(
    executor: impl PgExecutor<'_>,
    session: Uuid,
) -> Result<(), GatewayError> {
    sqlx::query!(
        "DELETE FROM gateway_class_answer_lengths WHERE class_session_id = $1",
        session,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn people_use(
    executor: impl PgExecutor<'_>,
    people: &[Uuid],
    since: OffsetDateTime,
    now: OffsetDateTime,
    recently: OffsetDateTime,
) -> Result<Vec<PersonRow>, GatewayError> {
    Ok(sqlx::query!(
        r#"SELECT p.user_id AS "user_id!",
                  (SELECT count(*) FROM gateway_usage u
                    WHERE u.user_id = p.user_id AND u.created_at >= $2 AND u.created_at <= $3) AS "requests!",
                  (EXISTS (SELECT 1 FROM gateway_usage u
                            WHERE u.user_id = p.user_id AND u.created_at > $4 AND u.created_at <= $3)
                   OR EXISTS (SELECT 1 FROM gateway_lab_tokens t
                               WHERE t.user_id = p.user_id AND t.revoked_at IS NULL AND t.expires_at > $3)) AS "here!"
           FROM unnest($1::uuid[]) AS p(user_id)"#,
        people,
        since,
        now,
        recently,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(|row| PersonRow {
        user: row.user_id,
        requests: row.requests,
        here: row.here,
    })
    .collect())
}

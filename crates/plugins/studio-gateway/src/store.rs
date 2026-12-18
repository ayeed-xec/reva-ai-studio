use std::num::NonZeroU32;

use sqlx::PgExecutor;
use studio_plugin::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::budget::{Period, Spend};
use crate::domain::{
    AccessKey, Caps, ChatUsage, ClassUsage, KeyName, LabCaps, LabId, LabToken, ModelOff, NewUsage,
    Outcome, PerClass, PersonalCaps, Priority, RequestKind, Settings, Source, tier_name,
};
use crate::error::GatewayError;

pub struct NewLabToken<'a> {
    pub id: Uuid,
    pub hash: &'a [u8; 32],
    pub user: UserId,
    pub lab: &'a LabId,
    pub expires_at: OffsetDateTime,
    pub at: OffsetDateTime,
}

pub struct NewAccessKey<'a> {
    pub id: Uuid,
    pub hash: &'a [u8; 32],
    pub user: UserId,
    pub name: &'a KeyName,
    pub expires_at: OffsetDateTime,
    pub at: OffsetDateTime,
}

pub struct TokenGrant {
    pub lab: LabId,
    pub lab_caps: Option<(Priority, Caps)>,
    pub personal: Option<Caps>,
}

pub async fn settings(executor: impl PgExecutor<'_>) -> Result<Settings, GatewayError> {
    let row = sqlx::query!(
        "SELECT max_in_flight, per_user_in_flight, max_waiting, per_user_waiting,
                queue_budget_seconds,
                live_class_slots, graded_work_slots, tutor_slots, playground_slots,
                lab_prompt_tokens, lab_completion_tokens,
                playground_prompt_tokens, playground_completion_tokens
         FROM gateway_settings WHERE singleton"
    )
    .fetch_one(executor)
    .await?;
    Ok(Settings {
        max_in_flight: positive("max_in_flight", row.max_in_flight)?,
        per_user_in_flight: positive("per_user_in_flight", row.per_user_in_flight)?,
        max_waiting: positive("max_waiting", row.max_waiting)?,
        per_user_waiting: positive("per_user_waiting", row.per_user_waiting)?,
        queue_budget_seconds: positive("queue_budget_seconds", row.queue_budget_seconds)?,
        slots: PerClass {
            live_class: positive("live_class_slots", row.live_class_slots)?,
            graded_work: positive("graded_work_slots", row.graded_work_slots)?,
            tutor: positive("tutor_slots", row.tutor_slots)?,
            playground: positive("playground_slots", row.playground_slots)?,
        },
        lab_caps: caps(
            "gateway_settings",
            row.lab_prompt_tokens,
            row.lab_completion_tokens,
        )?,
        playground_caps: caps(
            "gateway_settings",
            row.playground_prompt_tokens,
            row.playground_completion_tokens,
        )?,
    })
}

pub async fn save_settings(
    executor: impl PgExecutor<'_>,
    settings: &Settings,
    at: OffsetDateTime,
) -> Result<(), GatewayError> {
    sqlx::query!(
        "UPDATE gateway_settings SET
            max_in_flight = $1, per_user_in_flight = $2,
            max_waiting = $3, per_user_waiting = $4, queue_budget_seconds = $5,
            live_class_slots = $6, graded_work_slots = $7, tutor_slots = $8, playground_slots = $9,
            lab_prompt_tokens = $10, lab_completion_tokens = $11,
            playground_prompt_tokens = $12, playground_completion_tokens = $13,
            updated_at = $14
         WHERE singleton",
        stored(settings.max_in_flight)?,
        stored(settings.per_user_in_flight)?,
        stored(settings.max_waiting)?,
        stored(settings.per_user_waiting)?,
        stored(settings.queue_budget_seconds)?,
        stored(settings.slots.live_class)?,
        stored(settings.slots.graded_work)?,
        stored(settings.slots.tutor)?,
        stored(settings.slots.playground)?,
        stored(settings.lab_caps.prompt_tokens)?,
        stored(settings.lab_caps.completion_tokens)?,
        stored(settings.playground_caps.prompt_tokens)?,
        stored(settings.playground_caps.completion_tokens)?,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn labs(executor: impl PgExecutor<'_>) -> Result<Vec<LabCaps>, GatewayError> {
    sqlx::query!(
        r#"SELECT lab_id, priority AS "priority: Priority", prompt_tokens, completion_tokens
           FROM gateway_labs ORDER BY lab_id"#
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(|row| {
        Ok(LabCaps {
            lab_id: LabId::new(row.lab_id)?,
            priority: row.priority,
            caps: caps("gateway_labs", row.prompt_tokens, row.completion_tokens)?,
        })
    })
    .collect()
}

pub async fn save_lab(
    executor: impl PgExecutor<'_>,
    lab: &LabCaps,
    at: OffsetDateTime,
) -> Result<(), GatewayError> {
    sqlx::query!(
        "INSERT INTO gateway_labs (lab_id, priority, prompt_tokens, completion_tokens, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $5)
         ON CONFLICT (lab_id) DO UPDATE SET
            priority = EXCLUDED.priority,
            prompt_tokens = EXCLUDED.prompt_tokens,
            completion_tokens = EXCLUDED.completion_tokens,
            updated_at = EXCLUDED.updated_at",
        lab.lab_id.as_str(),
        lab.priority as Priority,
        stored(lab.caps.prompt_tokens)?,
        stored(lab.caps.completion_tokens)?,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn delete_lab(executor: impl PgExecutor<'_>, lab: &LabId) -> Result<bool, GatewayError> {
    let deleted = sqlx::query!("DELETE FROM gateway_labs WHERE lab_id = $1", lab.as_str())
        .execute(executor)
        .await?;
    Ok(deleted.rows_affected() > 0)
}

pub async fn personal_caps_list(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<PersonalCaps>, GatewayError> {
    sqlx::query!(
        "SELECT user_id, prompt_tokens, completion_tokens, reason
         FROM gateway_user_caps ORDER BY created_at"
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(|row| {
        Ok(PersonalCaps {
            user_id: UserId::from_uuid(row.user_id),
            caps: caps(
                "gateway_user_caps",
                row.prompt_tokens,
                row.completion_tokens,
            )?,
            reason: row.reason,
        })
    })
    .collect()
}

pub async fn personal_caps(
    executor: impl PgExecutor<'_>,
    user: UserId,
) -> Result<Option<Caps>, GatewayError> {
    sqlx::query!(
        "SELECT prompt_tokens, completion_tokens FROM gateway_user_caps WHERE user_id = $1",
        user.as_uuid(),
    )
    .fetch_optional(executor)
    .await?
    .map(|row| {
        caps(
            "gateway_user_caps",
            row.prompt_tokens,
            row.completion_tokens,
        )
    })
    .transpose()
}

pub async fn save_personal_caps(
    executor: impl PgExecutor<'_>,
    personal: &PersonalCaps,
    at: OffsetDateTime,
) -> Result<(), GatewayError> {
    sqlx::query!(
        "INSERT INTO gateway_user_caps (user_id, prompt_tokens, completion_tokens, reason, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $5)
         ON CONFLICT (user_id) DO UPDATE SET
            prompt_tokens = EXCLUDED.prompt_tokens,
            completion_tokens = EXCLUDED.completion_tokens,
            reason = EXCLUDED.reason,
            updated_at = EXCLUDED.updated_at",
        personal.user_id.as_uuid(),
        stored(personal.caps.prompt_tokens)?,
        stored(personal.caps.completion_tokens)?,
        personal.reason,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn delete_personal_caps(
    executor: impl PgExecutor<'_>,
    user: UserId,
) -> Result<bool, GatewayError> {
    let deleted = sqlx::query!(
        "DELETE FROM gateway_user_caps WHERE user_id = $1",
        user.as_uuid()
    )
    .execute(executor)
    .await?;
    Ok(deleted.rows_affected() > 0)
}

pub async fn insert_token(
    executor: impl PgExecutor<'_>,
    token: &NewLabToken<'_>,
) -> Result<(), GatewayError> {
    sqlx::query!(
        "INSERT INTO gateway_lab_tokens (id, token_hash, user_id, lab_id, expires_at, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $6)",
        token.id,
        token.hash.as_slice(),
        token.user.as_uuid(),
        token.lab.as_str(),
        token.expires_at,
        token.at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn active_tokens(
    executor: impl PgExecutor<'_>,
    user: UserId,
    now: OffsetDateTime,
) -> Result<Vec<LabToken>, GatewayError> {
    sqlx::query!(
        "SELECT id, lab_id, expires_at FROM gateway_lab_tokens
         WHERE user_id = $1 AND revoked_at IS NULL AND expires_at > $2
         ORDER BY expires_at DESC",
        user.as_uuid(),
        now,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(|row| {
        Ok(LabToken {
            id: row.id,
            lab_id: LabId::new(row.lab_id)?,
            expires_at: row.expires_at,
        })
    })
    .collect()
}

pub async fn revoke_token(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    user: UserId,
    at: OffsetDateTime,
) -> Result<bool, GatewayError> {
    let revoked = sqlx::query!(
        "UPDATE gateway_lab_tokens SET revoked_at = $3, updated_at = $3
         WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
        id,
        user.as_uuid(),
        at,
    )
    .execute(executor)
    .await?;
    Ok(revoked.rows_affected() > 0)
}

pub async fn token_grant(
    executor: impl PgExecutor<'_>,
    hash: &[u8; 32],
    user: UserId,
    now: OffsetDateTime,
) -> Result<Option<TokenGrant>, GatewayError> {
    let Some(row) = sqlx::query!(
        r#"SELECT t.lab_id,
                  l.priority AS "priority?: Priority",
                  l.prompt_tokens AS "lab_prompt_tokens?",
                  l.completion_tokens AS "lab_completion_tokens?",
                  u.prompt_tokens AS "personal_prompt_tokens?",
                  u.completion_tokens AS "personal_completion_tokens?"
           FROM gateway_lab_tokens t
           LEFT JOIN gateway_labs l ON l.lab_id = t.lab_id
           LEFT JOIN gateway_user_caps u ON u.user_id = t.user_id
           WHERE t.token_hash = $1 AND t.user_id = $2 AND t.revoked_at IS NULL AND t.expires_at > $3"#,
        hash.as_slice(),
        user.as_uuid(),
        now,
    )
    .fetch_optional(executor)
    .await?
    else {
        return Ok(None);
    };
    let lab_caps = match (
        row.priority,
        row.lab_prompt_tokens,
        row.lab_completion_tokens,
    ) {
        (Some(priority), Some(prompt), Some(completion)) => {
            Some((priority, caps("gateway_labs", prompt, completion)?))
        }
        _ => None,
    };
    let personal = match (row.personal_prompt_tokens, row.personal_completion_tokens) {
        (Some(prompt), Some(completion)) => Some(caps("gateway_user_caps", prompt, completion)?),
        _ => None,
    };
    Ok(Some(TokenGrant {
        lab: LabId::new(row.lab_id)?,
        lab_caps,
        personal,
    }))
}

pub async fn lock_access_keys(
    executor: impl PgExecutor<'_>,
    user: UserId,
) -> Result<(), GatewayError> {
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtextextended($1, 0))",
        user.as_uuid().to_string(),
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn insert_access_key(
    executor: impl PgExecutor<'_>,
    key: &NewAccessKey<'_>,
) -> Result<(), GatewayError> {
    sqlx::query!(
        "INSERT INTO gateway_access_keys (id, token_hash, user_id, name, expires_at, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $6)",
        key.id,
        key.hash.as_slice(),
        key.user.as_uuid(),
        key.name.as_str(),
        key.expires_at,
        key.at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn access_key_holders(
    executor: impl PgExecutor<'_>,
    now: OffsetDateTime,
) -> Result<Vec<Uuid>, GatewayError> {
    Ok(sqlx::query_scalar!(
        "SELECT DISTINCT user_id FROM gateway_access_keys
         WHERE revoked_at IS NULL AND expires_at > $1
         ORDER BY user_id",
        now,
    )
    .fetch_all(executor)
    .await?)
}

pub async fn active_access_keys(
    executor: impl PgExecutor<'_>,
    user: UserId,
    now: OffsetDateTime,
) -> Result<Vec<AccessKey>, GatewayError> {
    Ok(sqlx::query_as!(
        AccessKey,
        "SELECT id, name, created_at, last_used_at, expires_at FROM gateway_access_keys
         WHERE user_id = $1 AND revoked_at IS NULL AND expires_at > $2
         ORDER BY created_at DESC",
        user.as_uuid(),
        now,
    )
    .fetch_all(executor)
    .await?)
}

pub async fn use_access_key(
    executor: impl PgExecutor<'_>,
    hash: &[u8; 32],
    at: OffsetDateTime,
) -> Result<Option<UserId>, GatewayError> {
    Ok(sqlx::query_scalar!(
        "UPDATE gateway_access_keys SET last_used_at = $2
         WHERE token_hash = $1 AND revoked_at IS NULL AND expires_at > $2
         RETURNING user_id",
        hash.as_slice(),
        at,
    )
    .fetch_optional(executor)
    .await?
    .map(UserId::from_uuid))
}

pub struct SpendTotal {
    pub period: Period,
    pub spend: Spend,
}

pub async fn insert_usage(
    executor: impl PgExecutor<'_>,
    usage: &NewUsage,
) -> Result<Vec<SpendTotal>, GatewayError> {
    let billable = usage.outcome.billable(usage.completion_tokens);
    let (input, output) = if billable {
        (
            i64::from(usage.prompt_tokens),
            i64::from(usage.completion_tokens),
        )
    } else {
        (0, 0)
    };
    let refused = i64::from(usage.outcome == Outcome::Refused);
    let rows = sqlx::query!(
        r#"WITH raw AS (
               INSERT INTO gateway_usage (
                   id, user_id, lab_id, priority, model, kind, outcome,
                   requested_completion_tokens, granted_completion_tokens, prompt_tokens, completion_tokens,
                   queue_wait_ms, first_token_ms, duration_ms, source, tier, access_key_id,
                   created_at, updated_at)
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $18)
           ), daily AS (
               INSERT INTO gateway_usage_daily AS d
                   (day, user_id, source, model, lab_id, requests, refused, input_tokens, output_tokens, updated_at)
               VALUES ($19, $2, $15, $5, coalesce($3, ''), 1, $20, $21, $22, $18)
               ON CONFLICT (day, user_id, source, model, lab_id) DO UPDATE SET
                   requests = d.requests + 1,
                   refused = d.refused + EXCLUDED.refused,
                   input_tokens = d.input_tokens + EXCLUDED.input_tokens,
                   output_tokens = d.output_tokens + EXCLUDED.output_tokens,
                   updated_at = EXCLUDED.updated_at
           )
           INSERT INTO gateway_budget_spend AS s (user_id, period, starts_on, input_tokens, output_tokens, updated_at)
           VALUES ($2, 'day', $19, $21, $22, $18), ($2, 'month', $23, $21, $22, $18)
           ON CONFLICT (user_id, period, starts_on) DO UPDATE SET
               input_tokens = s.input_tokens + EXCLUDED.input_tokens,
               output_tokens = s.output_tokens + EXCLUDED.output_tokens,
               reserved_input = greatest(s.reserved_input - CASE WHEN s.period = 'day' THEN $24::bigint ELSE $26::bigint END, 0),
               reserved_output = greatest(s.reserved_output - CASE WHEN s.period = 'day' THEN $25::bigint ELSE $27::bigint END, 0),
               updated_at = EXCLUDED.updated_at
           RETURNING s.period AS "period: Period", s.input_tokens, s.output_tokens,
                     s.reserved_input, s.reserved_output, s.top_up_tokens, s.lifted"#,
        usage.id,
        usage.user.as_uuid(),
        usage.lab.as_ref().map(LabId::as_str),
        usage.priority as Option<Priority>,
        usage.model,
        usage.kind as RequestKind,
        usage.outcome as Outcome,
        usage.requested_completion_tokens.map(stored).transpose()?,
        usage.granted_completion_tokens.map(stored).transpose()?,
        count(usage.prompt_tokens),
        count(usage.completion_tokens),
        count(usage.queue_wait_ms),
        usage.first_token_ms.map(count),
        count(usage.duration_ms),
        usage.source as Source,
        usage.tier.map(tier_name),
        usage.access_key,
        usage.at,
        usage.day,
        refused,
        input,
        output,
        usage.month,
        usage.reserved_day.0,
        usage.reserved_day.1,
        usage.reserved_month.0,
        usage.reserved_month.1,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| SpendTotal {
            period: row.period,
            spend: Spend {
                input: row.input_tokens,
                output: row.output_tokens,
                reserved_input: row.reserved_input,
                reserved_output: row.reserved_output,
                top_up: row.top_up_tokens,
                lifted: row.lifted,
            },
        })
        .collect())
}

pub async fn access_key_id(
    executor: impl PgExecutor<'_>,
    hash: &[u8; 32],
    user: UserId,
    at: OffsetDateTime,
) -> Result<Option<Uuid>, GatewayError> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM gateway_access_keys
         WHERE token_hash = $1 AND user_id = $2 AND revoked_at IS NULL AND expires_at > $3",
    )
    .bind(hash.as_slice())
    .bind(user.as_uuid())
    .bind(at)
    .fetch_optional(executor)
    .await?)
}

pub async fn prune_usage(
    executor: impl PgExecutor<'_>,
    before: OffsetDateTime,
) -> Result<u64, GatewayError> {
    let deleted = sqlx::query!("DELETE FROM gateway_usage WHERE created_at < $1", before)
        .execute(executor)
        .await?;
    Ok(deleted.rows_affected())
}

pub async fn usage_since(
    executor: impl PgExecutor<'_>,
    since: OffsetDateTime,
) -> Result<Vec<ClassUsage>, GatewayError> {
    let rows = sqlx::query!(
        r#"SELECT priority AS "priority!: Priority",
                  count(*) AS "requests!",
                  count(*) FILTER (WHERE outcome = 'refused') AS "refused!",
                  count(*) FILTER (WHERE outcome = 'cut_short') AS "cut_short!",
                  count(*) FILTER (WHERE requested_completion_tokens > granted_completion_tokens) AS "clamped!",
                  coalesce(sum(prompt_tokens), 0)::bigint AS "prompt_tokens!",
                  coalesce(sum(completion_tokens), 0)::bigint AS "completion_tokens!",
                  coalesce(percentile_disc(0.95) WITHIN GROUP (ORDER BY queue_wait_ms), 0) AS "p95_queue_wait_ms!",
                  percentile_disc(0.95) WITHIN GROUP (ORDER BY first_token_ms) AS "p95_first_token_ms?"
           FROM gateway_usage
           WHERE created_at >= $1 AND priority IS NOT NULL
           GROUP BY priority
           ORDER BY priority"#,
        since,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| ClassUsage {
            priority: row.priority,
            requests: row.requests,
            refused: row.refused,
            cut_short: row.cut_short,
            clamped: row.clamped,
            prompt_tokens: row.prompt_tokens,
            completion_tokens: row.completion_tokens,
            p95_queue_wait_ms: row.p95_queue_wait_ms,
            p95_first_token_ms: row.p95_first_token_ms,
        })
        .collect())
}

pub async fn chat_usage_since(
    executor: impl PgExecutor<'_>,
    since: OffsetDateTime,
) -> Result<ChatUsage, GatewayError> {
    let (requests, refused, cut_short, prompt_tokens, completion_tokens): (i64, i64, i64, i64, i64) =
        sqlx::query_as(
            "SELECT count(*), count(*) FILTER (WHERE outcome = 'refused'), \
                    count(*) FILTER (WHERE outcome = 'cut_short'), \
                    coalesce(sum(prompt_tokens), 0)::bigint, coalesce(sum(completion_tokens), 0)::bigint \
             FROM gateway_usage WHERE created_at >= $1 AND source = 'chat'",
        )
        .bind(since)
        .fetch_one(executor)
        .await?;
    Ok(ChatUsage {
        requests,
        refused,
        cut_short,
        prompt_tokens,
        completion_tokens,
    })
}

pub async fn models_off(executor: impl PgExecutor<'_>) -> Result<Vec<ModelOff>, GatewayError> {
    Ok(sqlx::query_as!(
        ModelOff,
        "SELECT model, turned_off_at FROM gateway_models_off ORDER BY model"
    )
    .fetch_all(executor)
    .await?)
}

pub async fn turn_model_off(
    executor: impl PgExecutor<'_>,
    model: &str,
    by: UserId,
    at: OffsetDateTime,
) -> Result<(), GatewayError> {
    sqlx::query!(
        "INSERT INTO gateway_models_off (model, turned_off_by, turned_off_at)
         VALUES ($1, $2, $3)
         ON CONFLICT (model) DO NOTHING",
        model,
        by.as_uuid(),
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn turn_model_on(executor: impl PgExecutor<'_>, model: &str) -> Result<(), GatewayError> {
    sqlx::query!("DELETE FROM gateway_models_off WHERE model = $1", model)
        .execute(executor)
        .await?;
    Ok(())
}

fn positive(column: &'static str, value: i32) -> Result<NonZeroU32, GatewayError> {
    u32::try_from(value)
        .ok()
        .and_then(NonZeroU32::new)
        .ok_or(GatewayError::StoredValueOutOfRange { column })
}

fn caps(table: &'static str, prompt: i32, completion: i32) -> Result<Caps, GatewayError> {
    Ok(Caps {
        prompt_tokens: positive(table, prompt)?,
        completion_tokens: positive(table, completion)?,
    })
}

fn stored(value: NonZeroU32) -> Result<i32, GatewayError> {
    i32::try_from(value.get()).map_err(|_| GatewayError::StoredValueOutOfRange { column: "cap" })
}

fn count(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

pub async fn revoke_all_of(
    connection: &mut sqlx::PgConnection,
    user: UserId,
    at: OffsetDateTime,
) -> Result<u64, GatewayError> {
    let tokens = sqlx::query(
        "UPDATE gateway_lab_tokens SET revoked_at = $2, updated_at = $2
         WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(user.as_uuid())
    .bind(at)
    .execute(&mut *connection)
    .await?
    .rows_affected();
    let keys = sqlx::query(
        "UPDATE gateway_access_keys SET revoked_at = $2, updated_at = $2
         WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(user.as_uuid())
    .bind(at)
    .execute(&mut *connection)
    .await?
    .rows_affected();
    Ok(tokens + keys)
}

use sqlx::{FromRow, PgConnection, PgExecutor};
use studio_plugin::UserId;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::{KeyRules, KeyState, RoleBudget};
use crate::domain::NewUsage;
use crate::error::GatewayError;

const USAGE_OF_KEY: &str = "LEFT JOIN LATERAL (
        SELECT coalesce(sum(d.requests), 0)::bigint AS requests,
               coalesce(sum(d.refused), 0)::bigint AS refused,
               coalesce(sum(d.input_tokens), 0)::bigint AS input_tokens,
               coalesce(sum(d.output_tokens), 0)::bigint AS output_tokens
        FROM gateway_key_usage_daily d
        WHERE d.access_key_id = k.id
    ) u ON true";

#[derive(FromRow)]
struct RulesRow {
    default_lifetime_days: i32,
    max_lifetime_days: i32,
    keys_per_person: i32,
    requests_per_minute: i32,
    lab_priority: bool,
    pause_in_restricted_labs: bool,
}

#[derive(Clone, Debug, FromRow)]
pub struct OwnKeyRow {
    pub id: Uuid,
    pub name: String,
    pub created_at: OffsetDateTime,
    pub last_used_at: Option<OffsetDateTime>,
    pub expires_at: OffsetDateTime,
    pub requests: i64,
    pub refused: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

#[derive(Clone, Debug, FromRow)]
pub struct HeldKeyRow {
    pub id: Uuid,
    pub name: String,
    pub user_id: Uuid,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub role_key: Option<String>,
    pub role_name: Option<String>,
    pub disabled: bool,
    pub created_at: OffsetDateTime,
    pub last_used_at: Option<OffsetDateTime>,
    pub expires_at: OffsetDateTime,
    pub revoked_at: Option<OffsetDateTime>,
    pub revoke_reason: Option<String>,
    pub revoked_by_name: Option<String>,
    pub requests: i64,
    pub refused: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

#[derive(Clone, Debug, FromRow)]
pub struct KeyUsageRow {
    pub id: Uuid,
    pub name: String,
    pub user_id: Uuid,
    pub display_name: Option<String>,
    pub role_name: Option<String>,
    pub requests: i64,
    pub refused: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

#[derive(Clone, Debug, FromRow)]
pub struct Ended {
    pub id: Uuid,
    pub name: String,
    pub user_id: Uuid,
    pub expires_at: OffsetDateTime,
}

#[derive(Clone, Debug, FromRow)]
pub struct Standing {
    pub role_name: Option<String>,
    pub daily_tokens: Option<i64>,
}

fn unsigned(column: &'static str, value: i32) -> Result<u32, GatewayError> {
    u32::try_from(value).map_err(|_| GatewayError::StoredValueOutOfRange { column })
}

fn signed(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

pub async fn rules(executor: impl PgExecutor<'_>) -> Result<KeyRules, GatewayError> {
    let row: RulesRow = sqlx::query_as(
        "SELECT default_lifetime_days, max_lifetime_days, keys_per_person, requests_per_minute,
                lab_priority, pause_in_restricted_labs
         FROM gateway_key_settings WHERE singleton",
    )
    .fetch_one(executor)
    .await?;
    Ok(KeyRules {
        default_lifetime_days: unsigned("default_lifetime_days", row.default_lifetime_days)?,
        max_lifetime_days: unsigned("max_lifetime_days", row.max_lifetime_days)?,
        keys_per_person: unsigned("keys_per_person", row.keys_per_person)?,
        requests_per_minute: unsigned("requests_per_minute", row.requests_per_minute)?,
        lab_priority: row.lab_priority,
        pause_in_restricted_labs: row.pause_in_restricted_labs,
    })
}

pub async fn save_rules(
    executor: impl PgExecutor<'_>,
    rules: &KeyRules,
    by: UserId,
    at: OffsetDateTime,
) -> Result<(), GatewayError> {
    sqlx::query(
        "UPDATE gateway_key_settings SET
            default_lifetime_days = $1, max_lifetime_days = $2, keys_per_person = $3,
            requests_per_minute = $4, lab_priority = $5, pause_in_restricted_labs = $6,
            updated_by = $7, updated_at = $8
         WHERE singleton",
    )
    .bind(signed(rules.default_lifetime_days))
    .bind(signed(rules.max_lifetime_days))
    .bind(signed(rules.keys_per_person))
    .bind(signed(rules.requests_per_minute))
    .bind(rules.lab_priority)
    .bind(rules.pause_in_restricted_labs)
    .bind(by.as_uuid())
    .bind(at)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn role_budgets(executor: impl PgExecutor<'_>) -> Result<Vec<RoleBudget>, GatewayError> {
    Ok(sqlx::query_as(
        "SELECT r.key AS role, r.name, b.daily_tokens
         FROM gateway_roles r
         LEFT JOIN gateway_key_role_budgets b ON b.role_key = r.key
         ORDER BY r.builtin DESC, r.name",
    )
    .fetch_all(executor)
    .await?)
}

pub async fn save_role_budget(
    executor: impl PgExecutor<'_>,
    role: &str,
    daily_tokens: i64,
    by: UserId,
    at: OffsetDateTime,
) -> Result<(), GatewayError> {
    sqlx::query(
        "INSERT INTO gateway_key_role_budgets (role_key, daily_tokens, updated_by, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $4)
         ON CONFLICT (role_key) DO UPDATE SET
            daily_tokens = EXCLUDED.daily_tokens,
            updated_by = EXCLUDED.updated_by,
            updated_at = EXCLUDED.updated_at",
    )
    .bind(role)
    .bind(daily_tokens)
    .bind(by.as_uuid())
    .bind(at)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn delete_role_budget(
    executor: impl PgExecutor<'_>,
    role: &str,
) -> Result<(), GatewayError> {
    sqlx::query("DELETE FROM gateway_key_role_budgets WHERE role_key = $1")
        .bind(role)
        .execute(executor)
        .await?;
    Ok(())
}

pub async fn standing(
    executor: impl PgExecutor<'_>,
    user: UserId,
) -> Result<Option<Standing>, GatewayError> {
    Ok(sqlx::query_as(
        "SELECT p.role_name, b.daily_tokens
         FROM gateway_key_people p
         LEFT JOIN gateway_key_role_budgets b ON b.role_key = p.role_key
         WHERE p.user_id = $1",
    )
    .bind(user.as_uuid())
    .fetch_optional(executor)
    .await?)
}

#[derive(Clone, Debug, FromRow)]
pub struct GateRow {
    pub role_key: Option<String>,
    pub role_name: Option<String>,
    pub daily_tokens: Option<i64>,
    pub used_today: i64,
}

pub async fn gate(
    executor: impl PgExecutor<'_>,
    user: UserId,
    day: Date,
) -> Result<GateRow, GatewayError> {
    Ok(sqlx::query_as(
        "SELECT p.role_key, p.role_name, b.daily_tokens,
                (SELECT coalesce(sum(d.input_tokens + d.output_tokens), 0)::bigint
                 FROM gateway_key_usage_daily d
                 JOIN gateway_access_keys k ON k.id = d.access_key_id
                 WHERE k.user_id = $1 AND d.day = $2) AS used_today
         FROM (SELECT $1::uuid AS user_id) asked
         LEFT JOIN gateway_key_people p ON p.user_id = asked.user_id
         LEFT JOIN gateway_key_role_budgets b ON b.role_key = p.role_key",
    )
    .bind(user.as_uuid())
    .bind(day)
    .fetch_one(executor)
    .await?)
}

pub async fn tokens_on(
    executor: impl PgExecutor<'_>,
    user: UserId,
    day: Date,
) -> Result<i64, GatewayError> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce(sum(d.input_tokens + d.output_tokens), 0)::bigint
         FROM gateway_key_usage_daily d
         JOIN gateway_access_keys k ON k.id = d.access_key_id
         WHERE k.user_id = $1 AND d.day = $2",
    )
    .bind(user.as_uuid())
    .bind(day)
    .fetch_one(executor)
    .await?)
}

pub async fn own_keys(
    executor: impl PgExecutor<'_>,
    user: UserId,
    now: OffsetDateTime,
) -> Result<Vec<OwnKeyRow>, GatewayError> {
    Ok(sqlx::query_as(&format!(
        "SELECT k.id, k.name, k.created_at, k.last_used_at, k.expires_at,
                u.requests, u.refused, u.input_tokens, u.output_tokens
         FROM gateway_access_keys k
         {USAGE_OF_KEY}
         WHERE k.user_id = $1 AND k.revoked_at IS NULL AND k.expires_at > $2
         ORDER BY k.created_at DESC"
    ))
    .bind(user.as_uuid())
    .bind(now)
    .fetch_all(executor)
    .await?)
}

pub async fn held_keys(
    executor: impl PgExecutor<'_>,
    owner: Option<Uuid>,
    state: Option<KeyState>,
    now: OffsetDateTime,
    limit: usize,
) -> Result<Vec<HeldKeyRow>, GatewayError> {
    Ok(sqlx::query_as(&format!(
        "SELECT k.id, k.name, k.user_id, p.display_name, p.email, p.role_key, p.role_name,
                coalesce(p.disabled, false) AS disabled,
                k.created_at, k.last_used_at, k.expires_at, k.revoked_at, k.revoke_reason,
                r.display_name AS revoked_by_name,
                u.requests, u.refused, u.input_tokens, u.output_tokens
         FROM gateway_access_keys k
         LEFT JOIN gateway_key_people p ON p.user_id = k.user_id
         LEFT JOIN gateway_key_people r ON r.user_id = k.revoked_by
         {USAGE_OF_KEY}
         WHERE ($1::uuid IS NULL OR k.user_id = $1)
           AND ($2::text IS NULL OR $2 = CASE
                   WHEN k.revoked_at IS NOT NULL THEN 'revoked'
                   WHEN k.expires_at <= $3 THEN 'expired'
                   ELSE 'active' END)
         ORDER BY k.created_at DESC, k.id DESC
         LIMIT $4"
    ))
    .bind(owner)
    .bind(state.map(KeyState::key))
    .bind(now)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(executor)
    .await?)
}

pub async fn usage_by_key(
    executor: impl PgExecutor<'_>,
    from: Date,
    to: Date,
    limit: usize,
) -> Result<Vec<KeyUsageRow>, GatewayError> {
    Ok(sqlx::query_as(
        "SELECT k.id, k.name, k.user_id, p.display_name, p.role_name,
                sum(d.requests)::bigint AS requests,
                sum(d.refused)::bigint AS refused,
                sum(d.input_tokens)::bigint AS input_tokens,
                sum(d.output_tokens)::bigint AS output_tokens
         FROM gateway_key_usage_daily d
         JOIN gateway_access_keys k ON k.id = d.access_key_id
         LEFT JOIN gateway_key_people p ON p.user_id = k.user_id
         WHERE d.day BETWEEN $1 AND $2
         GROUP BY k.id, k.name, k.user_id, k.created_at, p.display_name, p.role_name
         ORDER BY sum(d.input_tokens + d.output_tokens) DESC, sum(d.requests) DESC, k.created_at DESC
         LIMIT $3",
    )
    .bind(from)
    .bind(to)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(executor)
    .await?)
}

pub async fn revoke_own(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    user: UserId,
    at: OffsetDateTime,
) -> Result<Option<String>, GatewayError> {
    Ok(sqlx::query_scalar(
        "UPDATE gateway_access_keys SET revoked_at = $3, revoked_by = $2, updated_at = $3
         WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL
         RETURNING name",
    )
    .bind(id)
    .bind(user.as_uuid())
    .bind(at)
    .fetch_optional(executor)
    .await?)
}

pub async fn revoke_any(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    by: UserId,
    reason: &str,
    at: OffsetDateTime,
) -> Result<Option<(String, Uuid)>, GatewayError> {
    Ok(sqlx::query_as(
        "UPDATE gateway_access_keys
         SET revoked_at = $3, revoked_by = $2, revoke_reason = $4, updated_at = $3
         WHERE id = $1 AND revoked_at IS NULL AND expires_at > $3
         RETURNING name, user_id",
    )
    .bind(id)
    .bind(by.as_uuid())
    .bind(at)
    .bind(reason)
    .fetch_optional(executor)
    .await?)
}

pub async fn explain_revoked(
    executor: impl PgExecutor<'_>,
    user: UserId,
    at: OffsetDateTime,
    reason: &str,
) -> Result<u64, GatewayError> {
    Ok(sqlx::query(
        "UPDATE gateway_access_keys SET revoke_reason = $3
         WHERE user_id = $1 AND revoked_at = $2 AND revoke_reason IS NULL AND revoked_by IS NULL",
    )
    .bind(user.as_uuid())
    .bind(at)
    .bind(reason)
    .execute(executor)
    .await?
    .rows_affected())
}

pub async fn note_expired(
    connection: &mut PgConnection,
    now: OffsetDateTime,
) -> Result<Vec<Ended>, GatewayError> {
    Ok(sqlx::query_as(
        "UPDATE gateway_access_keys SET expiry_noted_at = $1
         WHERE revoked_at IS NULL AND expiry_noted_at IS NULL AND expires_at <= $1
         RETURNING id, name, user_id, expires_at",
    )
    .bind(now)
    .fetch_all(connection)
    .await?)
}

pub async fn count_usage(
    executor: impl PgExecutor<'_>,
    usage: &NewUsage,
) -> Result<(), GatewayError> {
    let Some(key) = usage.access_key else {
        return Ok(());
    };
    let billable = usage.outcome.billable(usage.completion_tokens);
    let (input, output) = if billable {
        (
            i64::from(usage.prompt_tokens),
            i64::from(usage.completion_tokens),
        )
    } else {
        (0, 0)
    };
    sqlx::query(
        "INSERT INTO gateway_key_usage_daily AS d
            (access_key_id, day, requests, refused, input_tokens, output_tokens, updated_at)
         VALUES ($1, $2, 1, $3, $4, $5, $6)
         ON CONFLICT (access_key_id, day) DO UPDATE SET
            requests = d.requests + 1,
            refused = d.refused + EXCLUDED.refused,
            input_tokens = d.input_tokens + EXCLUDED.input_tokens,
            output_tokens = d.output_tokens + EXCLUDED.output_tokens,
            updated_at = EXCLUDED.updated_at",
    )
    .bind(key)
    .bind(usage.day)
    .bind(i64::from(usage.outcome == crate::domain::Outcome::Refused))
    .bind(input)
    .bind(output)
    .bind(usage.at)
    .execute(executor)
    .await?;
    Ok(())
}

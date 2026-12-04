use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgExecutor;
use studio_plugin::UserId;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::{Measure, Period, Rule, ScopeKind, Spend};
use crate::error::GatewayError;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    Role { role: String },
    Batch { id: Uuid },
    Person { id: Uuid },
}

impl Target {
    pub fn scope(&self) -> ScopeKind {
        match self {
            Self::Role { .. } => ScopeKind::Role,
            Self::Batch { .. } => ScopeKind::Batch,
            Self::Person { .. } => ScopeKind::Person,
        }
    }

    fn columns(&self) -> (Option<&str>, Option<Uuid>, Option<Uuid>) {
        match self {
            Self::Role { role } => (Some(role.as_str()), None, None),
            Self::Batch { id } => (None, Some(*id), None),
            Self::Person { id } => (None, None, Some(*id)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Budget {
    pub id: Uuid,
    pub target: Target,
    pub target_name: String,
    pub period: Period,
    pub measure: Measure,
    pub limit_tokens: Option<i64>,
    pub warn_percent: i16,
    pub reason: String,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

pub struct NewBudget<'a> {
    pub target: &'a Target,
    pub period: Period,
    pub measure: Measure,
    pub limit_tokens: Option<i64>,
    pub warn_percent: i16,
    pub reason: &'a str,
    pub by: UserId,
    pub at: OffsetDateTime,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub id: Uuid,
    pub action: String,
    pub target: Value,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub reason: String,
    pub changed_by: Uuid,
    pub changed_by_name: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub changed_at: OffsetDateTime,
}

pub struct NewChange<'a> {
    pub action: &'a str,
    pub target: Value,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub reason: &'a str,
    pub by: UserId,
    pub at: OffsetDateTime,
}

struct BudgetRow {
    id: Uuid,
    scope: ScopeKind,
    role: Option<String>,
    batch_id: Option<Uuid>,
    user_id: Option<Uuid>,
    target_name: Option<String>,
    period: Period,
    measure: Measure,
    limit_tokens: Option<i64>,
    warn_percent: i16,
    reason: String,
    updated_at: OffsetDateTime,
}

impl BudgetRow {
    fn budget(self) -> Result<Budget, GatewayError> {
        let missing = || GatewayError::StoredValueOutOfRange {
            column: "gateway_budgets",
        };
        let target = match self.scope {
            ScopeKind::Role => Target::Role {
                role: self.role.ok_or_else(missing)?,
            },
            ScopeKind::Batch => Target::Batch {
                id: self.batch_id.ok_or_else(missing)?,
            },
            ScopeKind::Person => Target::Person {
                id: self.user_id.ok_or_else(missing)?,
            },
        };
        let fallback = match &target {
            Target::Role { role } => role.clone(),
            Target::Batch { id } | Target::Person { id } => id.to_string(),
        };
        Ok(Budget {
            id: self.id,
            target,
            target_name: self.target_name.unwrap_or(fallback),
            period: self.period,
            measure: self.measure,
            limit_tokens: self.limit_tokens,
            warn_percent: self.warn_percent,
            reason: self.reason,
            updated_at: self.updated_at,
        })
    }
}

pub async fn rules_for(
    executor: impl PgExecutor<'_>,
    user: UserId,
) -> Result<Vec<Rule>, GatewayError> {
    Ok(sqlx::query!(
        r#"SELECT b.scope AS "scope: ScopeKind", b.period AS "period: Period",
                  b.measure AS "measure: Measure", b.limit_tokens, b.warn_percent
           FROM gateway_budgets b
           WHERE (b.scope = 'person' AND b.user_id = $1)
              OR (b.scope = 'batch' AND b.batch_id IN
                    (SELECT pb.batch_id FROM gateway_people_batches pb WHERE pb.user_id = $1))
              OR (b.scope = 'role' AND b.role =
                    (SELECT p.role FROM gateway_people p WHERE p.user_id = $1))"#,
        user.as_uuid(),
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(|row| Rule {
        scope: row.scope,
        period: row.period,
        measure: row.measure,
        limit: row.limit_tokens,
        warn_percent: row.warn_percent,
    })
    .collect())
}

pub async fn lock_spend(
    executor: &mut sqlx::PgConnection,
    user: UserId,
    period: Period,
    starts_on: Date,
    at: OffsetDateTime,
) -> Result<Spend, GatewayError> {
    sqlx::query!(
        "INSERT INTO gateway_budget_spend (user_id, period, starts_on, updated_at)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (user_id, period, starts_on) DO NOTHING",
        user.as_uuid(),
        period as Period,
        starts_on,
        at,
    )
    .execute(&mut *executor)
    .await?;
    let row = sqlx::query!(
        "SELECT input_tokens, output_tokens, reserved_input, reserved_output, top_up_tokens, lifted
         FROM gateway_budget_spend
         WHERE user_id = $1 AND period = $2 AND starts_on = $3
         FOR UPDATE",
        user.as_uuid(),
        period as Period,
        starts_on,
    )
    .fetch_one(&mut *executor)
    .await?;
    Ok(Spend {
        input: row.input_tokens,
        output: row.output_tokens,
        reserved_input: row.reserved_input,
        reserved_output: row.reserved_output,
        top_up: row.top_up_tokens,
        lifted: row.lifted,
    })
}

pub async fn reserve(
    executor: impl PgExecutor<'_>,
    user: UserId,
    period: Period,
    starts_on: Date,
    input: i64,
    output: i64,
) -> Result<(), GatewayError> {
    sqlx::query!(
        "UPDATE gateway_budget_spend
         SET reserved_input = reserved_input + $4, reserved_output = reserved_output + $5
         WHERE user_id = $1 AND period = $2 AND starts_on = $3",
        user.as_uuid(),
        period as Period,
        starts_on,
        input,
        output,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn spend_of(
    executor: impl PgExecutor<'_>,
    user: UserId,
    period: Period,
    starts_on: Date,
) -> Result<Spend, GatewayError> {
    Ok(sqlx::query!(
        "SELECT input_tokens, output_tokens, reserved_input, reserved_output, top_up_tokens, lifted
         FROM gateway_budget_spend
         WHERE user_id = $1 AND period = $2 AND starts_on = $3",
        user.as_uuid(),
        period as Period,
        starts_on,
    )
    .fetch_optional(executor)
    .await?
    .map(|row| Spend {
        input: row.input_tokens,
        output: row.output_tokens,
        reserved_input: row.reserved_input,
        reserved_output: row.reserved_output,
        top_up: row.top_up_tokens,
        lifted: row.lifted,
    })
    .unwrap_or_default())
}

pub async fn mark_warned(
    executor: impl PgExecutor<'_>,
    user: UserId,
    period: Period,
    starts_on: Date,
    at: OffsetDateTime,
) -> Result<bool, GatewayError> {
    let marked = sqlx::query!(
        "UPDATE gateway_budget_spend SET warned_at = $4
         WHERE user_id = $1 AND period = $2 AND starts_on = $3 AND warned_at IS NULL",
        user.as_uuid(),
        period as Period,
        starts_on,
        at,
    )
    .execute(executor)
    .await?;
    Ok(marked.rows_affected() > 0)
}

pub async fn top_up(
    executor: impl PgExecutor<'_>,
    user: UserId,
    period: Period,
    starts_on: Date,
    tokens: i64,
    at: OffsetDateTime,
) -> Result<(), GatewayError> {
    sqlx::query!(
        "INSERT INTO gateway_budget_spend (user_id, period, starts_on, top_up_tokens, updated_at)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (user_id, period, starts_on) DO UPDATE SET
            top_up_tokens = gateway_budget_spend.top_up_tokens + EXCLUDED.top_up_tokens,
            updated_at = EXCLUDED.updated_at",
        user.as_uuid(),
        period as Period,
        starts_on,
        tokens,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn lift(
    executor: impl PgExecutor<'_>,
    user: UserId,
    period: Period,
    starts_on: Date,
    lifted: bool,
    at: OffsetDateTime,
) -> Result<(), GatewayError> {
    sqlx::query!(
        "INSERT INTO gateway_budget_spend (user_id, period, starts_on, lifted, updated_at)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (user_id, period, starts_on) DO UPDATE SET
            lifted = EXCLUDED.lifted, updated_at = EXCLUDED.updated_at",
        user.as_uuid(),
        period as Period,
        starts_on,
        lifted,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn budgets(executor: impl PgExecutor<'_>) -> Result<Vec<Budget>, GatewayError> {
    sqlx::query_as!(
        BudgetRow,
        r#"SELECT b.id, b.scope AS "scope: ScopeKind", b.role, b.batch_id, b.user_id,
                  coalesce(c.name, u.display_name) AS target_name,
                  b.period AS "period: Period", b.measure AS "measure: Measure",
                  b.limit_tokens, b.warn_percent, b.reason, b.updated_at
           FROM gateway_budgets b
           LEFT JOIN gateway_batches c ON c.id = b.batch_id
           LEFT JOIN gateway_people u ON u.user_id = b.user_id
           ORDER BY b.scope, b.role, c.name, u.display_name, b.period"#
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(BudgetRow::budget)
    .collect()
}

pub async fn budget(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<Budget>, GatewayError> {
    sqlx::query_as!(
        BudgetRow,
        r#"SELECT b.id, b.scope AS "scope: ScopeKind", b.role, b.batch_id, b.user_id,
                  coalesce(c.name, u.display_name) AS target_name,
                  b.period AS "period: Period", b.measure AS "measure: Measure",
                  b.limit_tokens, b.warn_percent, b.reason, b.updated_at
           FROM gateway_budgets b
           LEFT JOIN gateway_batches c ON c.id = b.batch_id
           LEFT JOIN gateway_people u ON u.user_id = b.user_id
           WHERE b.id = $1"#,
        id,
    )
    .fetch_optional(executor)
    .await?
    .map(BudgetRow::budget)
    .transpose()
}

pub async fn budget_for(
    executor: impl PgExecutor<'_>,
    target: &Target,
    period: Period,
) -> Result<Option<Uuid>, GatewayError> {
    let (role, batch, user) = target.columns();
    Ok(sqlx::query_scalar!(
        "SELECT id FROM gateway_budgets
         WHERE scope = $1 AND period = $5
           AND (role = $2 OR $2 IS NULL)
           AND (batch_id = $3 OR $3 IS NULL)
           AND (user_id = $4 OR $4 IS NULL)",
        target.scope() as ScopeKind,
        role,
        batch,
        user,
        period as Period,
    )
    .fetch_optional(executor)
    .await?)
}

pub async fn batch_exists(
    executor: impl PgExecutor<'_>,
    batch: Uuid,
) -> Result<bool, GatewayError> {
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM gateway_batches WHERE id = $1) AS "exists!""#,
        batch,
    )
    .fetch_one(executor)
    .await?)
}

pub async fn save_budget(
    executor: impl PgExecutor<'_>,
    budget: &NewBudget<'_>,
) -> Result<Uuid, GatewayError> {
    let (role, batch, user) = budget.target.columns();
    Ok(sqlx::query_scalar!(
        "INSERT INTO gateway_budgets
            (id, scope, role, batch_id, user_id, period, measure, limit_tokens, warn_percent,
             reason, changed_by, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $12)
         ON CONFLICT (scope, role, batch_id, user_id, period) DO UPDATE SET
            measure = EXCLUDED.measure,
            limit_tokens = EXCLUDED.limit_tokens,
            warn_percent = EXCLUDED.warn_percent,
            reason = EXCLUDED.reason,
            changed_by = EXCLUDED.changed_by,
            updated_at = EXCLUDED.updated_at
         RETURNING id",
        Uuid::now_v7(),
        budget.target.scope() as ScopeKind,
        role,
        batch,
        user,
        budget.period as Period,
        budget.measure as Measure,
        budget.limit_tokens,
        budget.warn_percent,
        budget.reason,
        budget.by.as_uuid(),
        budget.at,
    )
    .fetch_one(executor)
    .await?)
}

pub async fn delete_budget(executor: impl PgExecutor<'_>, id: Uuid) -> Result<bool, GatewayError> {
    let deleted = sqlx::query!("DELETE FROM gateway_budgets WHERE id = $1", id)
        .execute(executor)
        .await?;
    Ok(deleted.rows_affected() > 0)
}

pub async fn record_change(
    executor: impl PgExecutor<'_>,
    change: NewChange<'_>,
) -> Result<(), GatewayError> {
    sqlx::query!(
        "INSERT INTO gateway_budget_changes (id, action, target, before, after, reason, changed_by, changed_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        Uuid::now_v7(),
        change.action,
        change.target,
        change.before,
        change.after,
        change.reason,
        change.by.as_uuid(),
        change.at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn changes(
    executor: impl PgExecutor<'_>,
    limit: i64,
) -> Result<Vec<Change>, GatewayError> {
    Ok(sqlx::query_as!(
        Change,
        r#"SELECT c.id, c.action, c.target, c.before, c.after, c.reason, c.changed_by,
                  u.display_name AS "changed_by_name?", c.changed_at
           FROM gateway_budget_changes c
           LEFT JOIN gateway_people u ON u.user_id = c.changed_by
           ORDER BY c.changed_at DESC, c.id DESC
           LIMIT $1"#,
        limit,
    )
    .fetch_all(executor)
    .await?)
}

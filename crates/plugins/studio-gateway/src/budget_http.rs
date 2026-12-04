use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use studio_plugin::{Caller, PluginState, Problem, UserId};
use uuid::Uuid;

use crate::budget::store::{self, Budget, Change, NewBudget, NewChange, Target};
use crate::budget::{Measure, Period, Windows, enforcing};
use crate::error::GatewayError;
use crate::usage::{self, BudgetStatus};

const ROLES: [&str; 4] = ["admin", "faculty", "researcher", "student"];
const MAX_LIMIT: i64 = 1_000_000_000_000;
const RECENT_CHANGES: i64 = 50;

#[derive(Serialize)]
pub struct BudgetBook {
    enforced: bool,
    budgets: Vec<Budget>,
    changes: Vec<Change>,
}

#[derive(Deserialize)]
pub struct BudgetRequest {
    target: Target,
    period: Period,
    measure: Measure,
    limit_tokens: Option<i64>,
    warn_percent: i16,
    #[serde(default)]
    reason: String,
}

#[derive(Deserialize)]
pub struct TopUpRequest {
    period: Period,
    tokens: i64,
    reason: String,
}

#[derive(Deserialize)]
pub struct LiftRequest {
    period: Period,
    lifted: bool,
    reason: String,
}

#[derive(Serialize)]
pub struct PersonBudgets {
    user_id: Uuid,
    budgets: Vec<BudgetStatus>,
}

fn invalid(message: &str) -> Problem {
    GatewayError::InvalidRequest(message.to_owned()).into()
}

fn snapshot(budget: Option<&Budget>) -> Option<Value> {
    budget.and_then(|budget| serde_json::to_value(budget).ok())
}

fn target_value(target: &Target) -> Value {
    serde_json::to_value(target).unwrap_or(Value::Null)
}

pub async fn book(State(state): State<PluginState>) -> Result<Json<BudgetBook>, Problem> {
    let pool = state.db.pool();
    Ok(Json(BudgetBook {
        enforced: enforcing(&state),
        budgets: store::budgets(pool).await?,
        changes: store::changes(pool, RECENT_CHANGES).await?,
    }))
}

pub async fn save(
    State(state): State<PluginState>,
    caller: Caller,
    Json(request): Json<BudgetRequest>,
) -> Result<Json<Budget>, Problem> {
    let reason = request.reason.trim();
    if let Some(limit) = request.limit_tokens
        && !(1..=MAX_LIMIT).contains(&limit)
    {
        return Err(invalid(
            "A budget is a whole number of tokens from 1 up to a trillion. Choose No limit to leave it open.",
        ));
    }
    if !(1..=99).contains(&request.warn_percent) {
        return Err(invalid("The warning level is a percentage from 1 to 99."));
    }
    match &request.target {
        Target::Role { role } if !ROLES.contains(&role.as_str()) => {
            return Err(invalid(
                "Choose one of the roles: admin, faculty, researcher or student.",
            ));
        }
        Target::Batch { id } if !store::batch_exists(state.db.pool(), *id).await? => {
            return Err(GatewayError::NotFound(
                "That batch no longer exists. Refresh the page and choose another.".to_owned(),
            )
            .into());
        }
        Target::Person { .. } if reason.is_empty() => {
            return Err(invalid(
                "Say why this person needs their own budget, for example an exam adjustment or a research project.",
            ));
        }
        _ => {}
    }
    let at = state.clock.now();
    let mut transaction = state.db.pool().begin().await.map_err(GatewayError::from)?;
    let before = match store::budget_for(&mut *transaction, &request.target, request.period).await?
    {
        Some(id) => store::budget(&mut *transaction, id).await?,
        None => None,
    };
    let id = store::save_budget(
        &mut *transaction,
        &NewBudget {
            target: &request.target,
            period: request.period,
            measure: request.measure,
            limit_tokens: request.limit_tokens,
            warn_percent: request.warn_percent,
            reason,
            by: caller.user(),
            at,
        },
    )
    .await?;
    let saved = store::budget(&mut *transaction, id)
        .await?
        .ok_or_else(|| GatewayError::NotFound("The budget was not saved.".to_owned()))?;
    store::record_change(
        &mut *transaction,
        NewChange {
            action: "set",
            target: target_value(&request.target),
            before: snapshot(before.as_ref()),
            after: snapshot(Some(&saved)),
            reason,
            by: caller.user(),
            at,
        },
    )
    .await?;
    transaction.commit().await.map_err(GatewayError::from)?;
    Ok(Json(saved))
}

pub async fn remove(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    let mut transaction = state.db.pool().begin().await.map_err(GatewayError::from)?;
    let Some(before) = store::budget(&mut *transaction, id).await? else {
        return Err(GatewayError::NotFound(
            "There is no budget with this id; it may already be removed.".to_owned(),
        )
        .into());
    };
    store::delete_budget(&mut *transaction, id).await?;
    store::record_change(
        &mut *transaction,
        NewChange {
            action: "removed",
            target: target_value(&before.target),
            before: snapshot(Some(&before)),
            after: None,
            reason: "",
            by: caller.user(),
            at: state.clock.now(),
        },
    )
    .await?;
    transaction.commit().await.map_err(GatewayError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn person(
    State(state): State<PluginState>,
    Path(user): Path<Uuid>,
) -> Result<Json<PersonBudgets>, Problem> {
    person_status(&state, user).await
}

pub async fn top_up(
    State(state): State<PluginState>,
    caller: Caller,
    Path(user): Path<Uuid>,
    Json(request): Json<TopUpRequest>,
) -> Result<Json<PersonBudgets>, Problem> {
    let reason = request.reason.trim();
    if !(1..=MAX_LIMIT).contains(&request.tokens) {
        return Err(invalid(
            "A top-up is a whole number of tokens from 1 up to a trillion.",
        ));
    }
    if reason.is_empty() {
        return Err(invalid("Say why this person gets extra tokens."));
    }
    let at = state.clock.now();
    let starts_on = Windows::at(at).starts_on(request.period);
    let mut transaction = state.db.pool().begin().await.map_err(GatewayError::from)?;
    store::top_up(
        &mut *transaction,
        UserId::from_uuid(user),
        request.period,
        starts_on,
        request.tokens,
        at,
    )
    .await?;
    store::record_change(
        &mut *transaction,
        NewChange {
            action: "top_up",
            target: target_value(&Target::Person { id: user }),
            before: None,
            after: Some(json!({
                "period": request.period,
                "starts_on": starts_on.to_string(),
                "tokens": request.tokens,
            })),
            reason,
            by: caller.user(),
            at,
        },
    )
    .await?;
    transaction.commit().await.map_err(GatewayError::from)?;
    person_status(&state, user).await
}

pub async fn lift(
    State(state): State<PluginState>,
    caller: Caller,
    Path(user): Path<Uuid>,
    Json(request): Json<LiftRequest>,
) -> Result<Json<PersonBudgets>, Problem> {
    let reason = request.reason.trim();
    if reason.is_empty() {
        return Err(invalid("Say why the cap is lifted or put back."));
    }
    let at = state.clock.now();
    let starts_on = Windows::at(at).starts_on(request.period);
    let mut transaction = state.db.pool().begin().await.map_err(GatewayError::from)?;
    store::lift(
        &mut *transaction,
        UserId::from_uuid(user),
        request.period,
        starts_on,
        request.lifted,
        at,
    )
    .await?;
    store::record_change(
        &mut *transaction,
        NewChange {
            action: "lifted",
            target: target_value(&Target::Person { id: user }),
            before: None,
            after: Some(json!({
                "period": request.period,
                "starts_on": starts_on.to_string(),
                "lifted": request.lifted,
            })),
            reason,
            by: caller.user(),
            at,
        },
    )
    .await?;
    transaction.commit().await.map_err(GatewayError::from)?;
    person_status(&state, user).await
}

async fn person_status(state: &PluginState, user: Uuid) -> Result<Json<PersonBudgets>, Problem> {
    Ok(Json(PersonBudgets {
        user_id: user,
        budgets: usage::budget_status(state.db.pool(), UserId::from_uuid(user), state.clock.now())
            .await?,
    }))
}

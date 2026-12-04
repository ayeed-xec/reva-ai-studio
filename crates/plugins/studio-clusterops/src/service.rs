use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;
use sqlx::PgConnection;
use studio_auth::service as people;
use studio_plugin::{Caller, PluginState};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::HIGH_RISK;
use crate::actions::{self, Action, Approval, Outcome, Refusal, Risk};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::runbooks::{self, NewRun, RunView, RunbookRefusal};
use crate::store::{self, ActionRow, RunRow};
use crate::{models, serving};

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Person {
    id: Uuid,
    display_name: Option<String>,
}

pub(crate) struct Names(HashMap<Uuid, String>);

impl Names {
    pub(crate) async fn load(state: &PluginState) -> Result<Self, ConsoleFailure> {
        Ok(Self(
            people::users(state.db.pool())
                .await?
                .into_iter()
                .map(|user| (user.id.as_uuid(), user.display_name))
                .collect(),
        ))
    }

    pub(crate) fn person(&self, id: Uuid) -> Person {
        Person {
            id,
            display_name: self.0.get(&id).cloned(),
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct ActionRecord {
    id: Uuid,
    by: Person,
    kind: String,
    target: String,
    reason: String,
    risk: Risk,
    pub(crate) outcome: Outcome,
    pub(crate) detail: String,
    before: Value,
    after: Value,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
}

pub(crate) struct Confirmation {
    pub(crate) action: Action,
    pub(crate) fingerprint: String,
    pub(crate) reason: String,
    pub(crate) typed_name: Option<String>,
}

pub(crate) async fn apply(
    state: &PluginState,
    console: &Console,
    caller: &Caller,
    confirmation: Confirmation,
) -> Result<ActionRecord, ConsoleFailure> {
    let mut transaction = state.db.pool().begin().await?;
    match apply_locked(state, console, caller, confirmation, &mut transaction).await {
        Ok((row, copies)) => {
            transaction.commit().await?;
            models::copy::start(state, &copies).await;
            let names = Names::load(state).await?;
            Ok(record(row, &names))
        }
        Err(failure) => {
            transaction.rollback().await?;
            Err(failure)
        }
    }
}

pub(crate) async fn apply_now(
    state: &PluginState,
    console: &Console,
    caller: &Caller,
    action: Action,
    reason: &str,
) -> Result<ActionRecord, ConsoleFailure> {
    let plan = actions::prepare(state, console, &action).await?;
    let confirmation = Confirmation {
        fingerprint: plan.fingerprint,
        typed_name: plan.confirm_by_typing,
        reason: reason.to_owned(),
        action,
    };
    apply(state, console, caller, confirmation).await
}

async fn apply_locked(
    state: &PluginState,
    console: &Console,
    caller: &Caller,
    confirmation: Confirmation,
    transaction: &mut PgConnection,
) -> Result<(ActionRow, Vec<Uuid>), ConsoleFailure> {
    if !store::take_cluster_lock(transaction).await? {
        return Err(Refusal::Busy.into());
    }
    let plan = actions::prepare(state, console, &confirmation.action).await?;
    actions::approve(
        &plan,
        &Approval {
            reason: &confirmation.reason,
            typed_name: confirmation.typed_name.as_deref(),
            fingerprint: &confirmation.fingerprint,
            may_take_high_risk: caller.holds(HIGH_RISK),
        },
    )?;
    let (outcome, detail) = if console.dry_run_only {
        (
            Outcome::DryRun,
            format!(
                "Checked only: {}. The console is in dry-run mode, so nothing was sent to the cluster.",
                plan.summary
            ),
        )
    } else if let Some(seed) = &plan.change {
        serving::begin(
            &mut *transaction,
            seed,
            &plan.summary,
            caller.user().as_uuid(),
            &confirmation.reason,
            state.clock.now(),
        )
        .await?
    } else {
        actions::execute(console, &plan).await
    };
    let copies = match (&plan.copy, outcome) {
        (Some(seed), Outcome::Done) => {
            models::copy::record(&mut *transaction, seed, state.clock.now()).await?
        }
        _ => Vec::new(),
    };
    let row = ActionRow {
        id: Uuid::now_v7(),
        actor: caller.user().as_uuid(),
        kind: plan.action.name().to_owned(),
        target: plan.action.target().to_owned(),
        reason: confirmation.reason.trim().to_owned(),
        risk: plan.risk,
        before: plan.before,
        after: plan.after,
        outcome,
        detail,
        created_at: state.clock.now(),
    };
    store::record_action(&mut *transaction, &row).await?;
    Ok((row, copies))
}

pub(crate) async fn history(state: &PluginState) -> Result<Vec<ActionRecord>, ConsoleFailure> {
    let rows = store::recent_actions(state.db.pool()).await?;
    let names = Names::load(state).await?;
    Ok(rows.into_iter().map(|row| record(row, &names)).collect())
}

fn record(row: ActionRow, names: &Names) -> ActionRecord {
    ActionRecord {
        id: row.id,
        by: names.person(row.actor),
        kind: row.kind,
        target: row.target,
        reason: row.reason,
        risk: row.risk,
        outcome: row.outcome,
        detail: row.detail,
        before: row.before,
        after: row.after,
        at: row.created_at,
    }
}

pub(crate) async fn runs(state: &PluginState) -> Result<Vec<RunView>, ConsoleFailure> {
    let rows = store::runs(state.db.pool()).await?;
    let names = Names::load(state).await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| runbooks::view(row, &names))
        .collect())
}

pub(crate) async fn start_run(
    state: &PluginState,
    caller: &Caller,
    request: &NewRun,
) -> Result<RunView, ConsoleFailure> {
    let (runbook, subject, reason) = runbooks::check(request)?;
    let now = state.clock.now();
    let by = caller.user().as_uuid();
    let row = RunRow {
        id: Uuid::now_v7(),
        runbook: runbook.id.to_owned(),
        subject,
        reason,
        started_by: by,
        steps_done: 0,
        step_count: runbook.step_count(),
        updated_by: by,
        created_at: now,
        updated_at: now,
    };
    store::start_run(state.db.pool(), &row).await?;
    let names = Names::load(state).await?;
    runbooks::view(row, &names).ok_or_else(|| RunbookRefusal::UnknownRun.into())
}

pub(crate) async fn finish_step(
    state: &PluginState,
    caller: &Caller,
    id: Uuid,
) -> Result<RunView, ConsoleFailure> {
    let mut transaction = state.db.pool().begin().await?;
    let row = store::run_for_update(&mut *transaction, id)
        .await?
        .ok_or(RunbookRefusal::UnknownRun)?;
    if row.steps_done >= row.step_count {
        return Err(RunbookRefusal::AlreadyFinished.into());
    }
    let now = state.clock.now();
    store::mark_step_done(&mut *transaction, id, caller.user().as_uuid(), now).await?;
    transaction.commit().await?;
    let names = Names::load(state).await?;
    runbooks::view(
        RunRow {
            steps_done: row.steps_done.saturating_add(1),
            updated_by: caller.user().as_uuid(),
            updated_at: now,
            ..row
        },
        &names,
    )
    .ok_or_else(|| RunbookRefusal::UnknownRun.into())
}

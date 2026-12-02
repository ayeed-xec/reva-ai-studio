use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use studio_plugin::{Caller, PluginState};
use time::OffsetDateTime;
use uuid::Uuid;

use super::store::{self, ChangeRow};
use super::view::{ChangeView, stopped_note, view};
use super::{ChangeSeed, Scene, steps};
use crate::HIGH_RISK;
use crate::actions::{Outcome, Refusal, Risk};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::service::Names;
use crate::store::{self as history, ActionRow};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "clusterops_serving_change", rename_all = "snake_case")]
pub(crate) enum ChangeKind {
    SwitchModel,
    ChangeSettings,
    AddEngine,
    RemoveEngine,
}

#[derive(Clone, Copy)]
pub(super) enum Wait {
    Nothing,
    EngineGone,
    EngineSettled,
    CacheReady,
    OthersReady,
    RouterReady,
}

#[derive(Clone, Copy)]
pub(super) enum Act {
    StopEngine,
    RestartCache,
    LoadSettings,
    RecreateEngine,
    CreateEngine,
    DeleteEngine,
    RestartOtherEngines,
    RestartRouter,
    Check,
}

const SWITCH: [(Wait, Act); 6] = [
    (Wait::Nothing, Act::StopEngine),
    (Wait::EngineGone, Act::RestartCache),
    (Wait::CacheReady, Act::LoadSettings),
    (Wait::Nothing, Act::RecreateEngine),
    (Wait::EngineSettled, Act::RestartRouter),
    (Wait::RouterReady, Act::Check),
];

const SETTINGS: [(Wait, Act); 4] = [
    (Wait::Nothing, Act::LoadSettings),
    (Wait::Nothing, Act::RecreateEngine),
    (Wait::EngineSettled, Act::RestartRouter),
    (Wait::RouterReady, Act::Check),
];

const ADD: [(Wait, Act); 5] = [
    (Wait::Nothing, Act::CreateEngine),
    (Wait::EngineSettled, Act::RestartCache),
    (Wait::CacheReady, Act::RestartOtherEngines),
    (Wait::OthersReady, Act::RestartRouter),
    (Wait::RouterReady, Act::Check),
];

const REMOVE: [(Wait, Act); 5] = [
    (Wait::Nothing, Act::DeleteEngine),
    (Wait::EngineGone, Act::RestartCache),
    (Wait::CacheReady, Act::RestartOtherEngines),
    (Wait::OthersReady, Act::RestartRouter),
    (Wait::RouterReady, Act::Check),
];

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Move {
    Continue,
    RollBack,
    Close,
}

enum Ran {
    Waiting(String),
    Done(String),
    Failed(String),
}

impl ChangeKind {
    pub(super) fn steps(self) -> &'static [(Wait, Act)] {
        match self {
            Self::SwitchModel => &SWITCH,
            Self::ChangeSettings => &SETTINGS,
            Self::AddEngine => &ADD,
            Self::RemoveEngine => &REMOVE,
        }
    }

    pub(crate) fn step_titles(self) -> Vec<&'static str> {
        self.steps().iter().map(|&(_, act)| act.title()).collect()
    }

    fn step_count(self) -> i16 {
        i16::try_from(self.steps().len()).unwrap_or(i16::MAX)
    }

    fn name(self) -> &'static str {
        match self {
            Self::SwitchModel => "switch_model",
            Self::ChangeSettings => "change_engine_settings",
            Self::AddEngine => "add_engine",
            Self::RemoveEngine => "remove_engine",
        }
    }

    fn inverse(self) -> Self {
        match self {
            Self::SwitchModel | Self::ChangeSettings => self,
            Self::AddEngine => Self::RemoveEngine,
            Self::RemoveEngine => Self::AddEngine,
        }
    }
}

impl Act {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::StopEngine => "Stop the engine",
            Self::RestartCache => "Restart the cache server to free GPU memory",
            Self::LoadSettings => "Give the engine its new settings",
            Self::RecreateEngine => "Recreate the engine so it starts with them",
            Self::CreateEngine => "Create the new engine",
            Self::DeleteEngine => "Delete the engine",
            Self::RestartOtherEngines => "Restart the tier's other engines so they reconnect",
            Self::RestartRouter => "Restart the router so it finds the engines",
            Self::Check => "Check that the tier answers",
        }
    }
}

impl ChangeRow {
    pub(super) fn finished(&self) -> bool {
        self.steps_done >= self.step_count
    }

    pub(super) fn current(&self) -> Option<(Wait, Act)> {
        usize::try_from(self.steps_done)
            .ok()
            .and_then(|done| self.kind.steps().get(done).copied())
    }
}

pub(crate) async fn begin(
    connection: &mut PgConnection,
    seed: &ChangeSeed,
    summary: &str,
    by: Uuid,
    reason: &str,
    now: OffsetDateTime,
) -> Result<(Outcome, String), ConsoleFailure> {
    if store::open_change(&mut *connection, &seed.tier)
        .await?
        .is_some()
    {
        return Err(Refusal::NotAllowed(format!(
            "The {} tier already has a serving change in progress. Finish it, roll it back or close it on the Model serving page first.",
            seed.tier
        ))
        .into());
    }
    let steps = seed.kind.step_count();
    store::insert_change(
        &mut *connection,
        &ChangeRow {
            id: Uuid::now_v7(),
            kind: seed.kind,
            tier: seed.tier.clone(),
            engine: seed.engine.clone(),
            wanted: seed.wanted.clone(),
            previous: seed.previous.clone(),
            reason: reason.trim().to_owned(),
            steps_done: 0,
            step_count: steps,
            stopped: None,
            rolled_back: false,
            started_by: by,
            updated_by: by,
            created_at: now,
            updated_at: now,
        },
    )
    .await?;
    Ok((
        Outcome::Done,
        format!(
            "Started: {summary}, in {steps} steps. The Model serving page runs them in order and shows where it is."
        ),
    ))
}

pub(super) async fn advance(
    state: &PluginState,
    console: &Console,
    caller: &Caller,
    id: Uuid,
    request: Move,
) -> Result<ChangeView, ConsoleFailure> {
    if !caller.holds(HIGH_RISK) {
        return Err(Refusal::HighRiskNotAllowed.into());
    }
    let mut transaction = state.db.pool().begin().await?;
    if !history::take_cluster_lock(&mut transaction).await? {
        return Err(Refusal::Busy.into());
    }
    let mut row = store::change_for_update(&mut *transaction, id)
        .await?
        .ok_or_else(|| {
            ConsoleFailure::Missing(
                "This serving change does not exist. Reload the Model serving page.".to_owned(),
            )
        })?;
    if row.finished() {
        return Err(Refusal::NothingToChange(
            "This serving change is already finished. Reload the Model serving page.".to_owned(),
        )
        .into());
    }
    let now = state.clock.now();
    let by = caller.user().as_uuid();
    let step = row.steps_done;
    let (outcome, detail) = match request {
        Move::Continue => match run(console, &row).await? {
            Ran::Waiting(note) => {
                let names = Names::load(state).await?;
                return Ok(view(row, &names, Some(note)));
            }
            Ran::Done(detail) => {
                row.steps_done = row.steps_done.saturating_add(1);
                row.stopped = None;
                (Outcome::Done, detail)
            }
            Ran::Failed(error) => {
                row.stopped = Some(stopped_note(&row, &error));
                (Outcome::Failed, error)
            }
        },
        Move::RollBack => {
            roll_back(&mut row);
            (
                Outcome::Done,
                "Rolled back: the steps start again from the first one, this time with the earlier settings."
                    .to_owned(),
            )
        }
        Move::Close => {
            row.stopped = Some(format!(
                "Closed at step {} of {} before it finished. Check the tier on this page; the cluster may be half changed.",
                row.steps_done.saturating_add(1),
                row.step_count
            ));
            row.steps_done = row.step_count;
            (Outcome::Done, "Closed without finishing.".to_owned())
        }
    };
    row.updated_by = by;
    row.updated_at = now;
    store::save_change(&mut *transaction, &row).await?;
    history::record_action(
        &mut *transaction,
        &ActionRow {
            id: Uuid::now_v7(),
            actor: by,
            kind: row.kind.name().to_owned(),
            target: row.engine.clone(),
            reason: row.reason.clone(),
            risk: Risk::High,
            before: json!({ "step": step.saturating_add(1) }),
            after: json!({ "steps_done": row.steps_done, "step_count": row.step_count }),
            outcome,
            detail,
            created_at: now,
        },
    )
    .await?;
    transaction.commit().await?;
    let names = Names::load(state).await?;
    Ok(view(row, &names, None))
}

pub(super) async fn recent(state: &PluginState) -> Result<Vec<ChangeView>, ConsoleFailure> {
    let rows = store::recent_changes(state.db.pool()).await?;
    let names = Names::load(state).await?;
    Ok(rows
        .into_iter()
        .map(|row| view(row, &names, None))
        .collect())
}

fn roll_back(row: &mut ChangeRow) {
    row.kind = row.kind.inverse();
    std::mem::swap(&mut row.wanted, &mut row.previous);
    row.steps_done = 0;
    row.step_count = row.kind.step_count();
    row.stopped = None;
    row.rolled_back = !row.rolled_back;
}

async fn run(console: &Console, row: &ChangeRow) -> Result<Ran, ConsoleFailure> {
    let Some((wait, act)) = row.current() else {
        return Ok(Ran::Done("Nothing is left to do.".to_owned()));
    };
    let scene = Scene::look(console).await?;
    if let Some(note) = steps::pending(wait, &scene, row) {
        return Ok(Ran::Waiting(format!(
            "Step {} of {}: {note}",
            row.steps_done.saturating_add(1),
            row.step_count
        )));
    }
    Ok(match steps::perform(act, console, &scene, row).await {
        Ok(detail) => Ran::Done(detail),
        Err(error) => Ran::Failed(error),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn row(kind: ChangeKind, wanted: Value, previous: Value) -> ChangeRow {
        let now = OffsetDateTime::UNIX_EPOCH;
        ChangeRow {
            id: Uuid::nil(),
            kind,
            tier: "student".to_owned(),
            engine: "student-llm".to_owned(),
            wanted,
            previous,
            reason: "New term".to_owned(),
            steps_done: 3,
            step_count: kind.step_count(),
            stopped: Some("Stopped".to_owned()),
            rolled_back: false,
            started_by: Uuid::nil(),
            updated_by: Uuid::nil(),
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn a_switch_stops_the_engine_first_and_restarts_the_router_last() {
        let titles = ChangeKind::SwitchModel.step_titles();

        assert_eq!(titles.first(), Some(&"Stop the engine"));
        assert_eq!(
            titles.get(4),
            Some(&"Restart the router so it finds the engines")
        );
        assert_eq!(titles.last(), Some(&"Check that the tier answers"));
    }

    #[test]
    fn rolling_back_runs_the_opposite_change_from_the_first_step() {
        let mut added = row(
            ChangeKind::AddEngine,
            json!({ "new": true }),
            json!({ "new": false }),
        );

        roll_back(&mut added);

        assert_eq!(added.kind, ChangeKind::RemoveEngine);
        assert_eq!(added.wanted, json!({ "new": false }));
        assert_eq!(added.steps_done, 0);
        assert_eq!(added.stopped, None);
        assert!(added.rolled_back);
    }

    #[test]
    fn a_stopped_change_says_where_it_stopped_and_how_to_go_on() {
        let switch = row(ChangeKind::SwitchModel, Value::Null, Value::Null);

        let note = stopped_note(&switch, "the cluster refused to delete deployments");

        assert_eq!(
            note,
            "Stopped at step 4 of 6 (Recreate the engine so it starts with them): the cluster refused to delete deployments. Press Continue to try step 4 again once the cause is fixed, or Roll back to put the previous model back."
        );
    }
}

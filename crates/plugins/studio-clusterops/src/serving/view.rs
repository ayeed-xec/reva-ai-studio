use std::cmp::Ordering;

use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use super::change::ChangeKind;
use super::engine;
use super::store::ChangeRow;
use crate::service::{Names, Person};

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum ChangeState {
    Running,
    Stopped,
    Finished,
    Closed,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum StepState {
    Done,
    Current,
    Stopped,
    ToDo,
}

#[derive(Debug, Serialize)]
struct StepView {
    title: &'static str,
    state: StepState,
}

#[derive(Debug, Serialize)]
pub(crate) struct ChangeView {
    id: Uuid,
    kind: ChangeKind,
    tier: String,
    engine: String,
    reason: String,
    rolled_back: bool,
    state: ChangeState,
    steps: Vec<StepView>,
    note: String,
    waiting: bool,
    started_by: Person,
    #[serde(with = "time::serde::rfc3339")]
    started_at: OffsetDateTime,
    last_by: Person,
    #[serde(with = "time::serde::rfc3339")]
    last_at: OffsetDateTime,
}

pub(super) fn finished_note(row: &ChangeRow) -> String {
    let engine = &row.engine;
    let served = engine::served_name(&row.wanted).unwrap_or(engine);
    let done = match row.kind {
        ChangeKind::SwitchModel => format!(
            "{engine} now serves {served}. Chat and the model lists show it already; tell people the new model name."
        ),
        ChangeKind::ChangeSettings => {
            format!("{engine} runs with its new settings and the router found it.")
        }
        ChangeKind::AddEngine => format!("{engine} serves {served} on the {} tier.", row.tier),
        ChangeKind::RemoveEngine => format!(
            "{engine} is removed. Its model volume and files are kept; the runbook Clean up after removing an engine says what to do with them."
        ),
    };
    if row.rolled_back {
        format!("Rolled back. {done}")
    } else {
        format!("Finished. {done}")
    }
}

pub(super) fn stopped_note(row: &ChangeRow, error: &str) -> String {
    let step = row.steps_done.saturating_add(1);
    let title = row.current().map_or("", |(_, act)| act.title());
    let undo = match row.kind {
        ChangeKind::SwitchModel => "put the previous model back",
        ChangeKind::ChangeSettings => "put the previous settings back",
        ChangeKind::AddEngine => "remove the new engine again",
        ChangeKind::RemoveEngine => "create the engine again",
    };
    format!(
        "Stopped at step {step} of {} ({title}): {error}. Press Continue to try step {step} again once the cause is fixed, or Roll back to {undo}.",
        row.step_count
    )
}

pub(super) fn view(row: ChangeRow, names: &Names, waiting: Option<String>) -> ChangeView {
    let done = usize::try_from(row.steps_done).unwrap_or(0);
    let state = match (row.finished(), row.stopped.is_some()) {
        (true, true) => ChangeState::Closed,
        (true, false) => ChangeState::Finished,
        (false, true) => ChangeState::Stopped,
        (false, false) => ChangeState::Running,
    };
    let steps = row
        .kind
        .steps()
        .iter()
        .enumerate()
        .map(|(at, &(_, act))| StepView {
            title: act.title(),
            state: match at.cmp(&done) {
                Ordering::Less => StepState::Done,
                Ordering::Equal if row.stopped.is_some() => StepState::Stopped,
                Ordering::Equal => StepState::Current,
                Ordering::Greater => StepState::ToDo,
            },
        })
        .collect();
    let is_waiting = waiting.is_some();
    let note = match (&state, waiting, &row.stopped) {
        (_, Some(note), _) => note,
        (ChangeState::Finished, None, _) => finished_note(&row),
        (_, None, Some(stopped)) => stopped.clone(),
        (_, None, None) => format!(
            "Step {} of {}: {}.",
            row.steps_done.saturating_add(1),
            row.step_count,
            row.current().map_or("", |(_, act)| act.title())
        ),
    };
    ChangeView {
        id: row.id,
        kind: row.kind,
        rolled_back: row.rolled_back,
        state,
        steps,
        note,
        waiting: is_waiting,
        started_by: names.person(row.started_by),
        started_at: row.created_at,
        last_by: names.person(row.updated_by),
        last_at: row.updated_at,
        tier: row.tier,
        engine: row.engine,
        reason: row.reason,
    }
}

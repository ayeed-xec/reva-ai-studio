use std::num::NonZeroU32;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::Serialize;
use studio_plugin::{Caller, PluginState, PolicyField, Problem};
use studio_ports::notebooks::{ServerState, StopReason};
use studio_ports::seats::{SeatEvent, SeatState, SeatView};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::NotebookError;
use crate::hub::hub_name;
use crate::sections::store as sections;
use crate::shelf::RunsOn;
use crate::{Shared, http, runtime};

pub const EXECUTION_TIMEOUT_MINUTES: PolicyField = PolicyField::number(
    "notebooks.execution_timeout_minutes",
    "Longest a notebook cell may run",
    "A cell that runs longer is stopped so endless code affects only that student. 0 means no limit.",
    (0, 600),
    30,
    "minutes",
);

pub const PRACTICE_REQUESTS: &str = "/planner/practice";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SeatPhase {
    None,
    Planned,
    Notified,
    Active,
    Waiting,
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Switched {
    ToGpu,
    ToCpu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stopped {
    MemoryExceeded,
    TimedOut,
}

#[derive(Debug, Clone, Serialize)]
pub struct SeatStatus {
    phase: SeatPhase,
    #[serde(with = "time::serde::rfc3339::option")]
    starts_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    ends_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    lab_ends_at: Option<OffsetDateTime>,
    gpu_gb: Option<u16>,
    notice_minutes: u32,
    editable: bool,
    switched: Option<Switched>,
    stopped: Option<Stopped>,
    message: Option<String>,
    practice_requests: &'static str,
}

pub(crate) fn phase(view: &SeatView, now: OffsetDateTime) -> SeatPhase {
    match &view.turn {
        Some(turn) => match turn.state {
            SeatState::Planned => SeatPhase::Planned,
            SeatState::Notified => SeatPhase::Notified,
            SeatState::Active => SeatPhase::Active,
        },
        None if view.waiting => SeatPhase::Waiting,
        None if view.lab_ends_at.is_some_and(|ends| now >= ends) => SeatPhase::Ended,
        None => SeatPhase::None,
    }
}

pub(crate) fn editable(
    view: &SeatView,
    due_at: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> bool {
    match (view.lab_ends_at, due_at) {
        (Some(ends), _) if now < ends => true,
        (_, Some(due)) if view.editable_on_cpu_until_due => now < due,
        (Some(_), _) => false,
        (None, Some(due)) => now < due,
        (None, None) => true,
    }
}

pub(crate) fn stop_message(stopped: Stopped) -> &'static str {
    match stopped {
        Stopped::MemoryExceeded => {
            "Your code used more GPU memory than your seat holds, so only your notebook was stopped. Your files are kept; use smaller batches or a smaller model and run again."
        }
        Stopped::TimedOut => {
            "A cell ran longer than the time limit, so only your notebook was stopped. Your files are kept; check for a loop that never ends and run again."
        }
    }
}

pub(crate) fn timeout(state: &PluginState) -> Option<NonZeroU32> {
    let minutes = u32::try_from(state.policy().number(&EXECUTION_TIMEOUT_MINUTES)).unwrap_or(0);
    NonZeroU32::new(minutes.saturating_mul(60))
}

pub(crate) async fn may_run_gpu(
    shared: &Shared,
    caller: &Caller,
    lab: Uuid,
    now: OffsetDateTime,
) -> Result<u16, NotebookError> {
    let view = shared
        .seats()
        .seen(caller.user().as_uuid(), lab, now)
        .await?;
    match view.turn {
        Some(turn)
            if turn.state == SeatState::Active
                && view.lab_ends_at.is_some_and(|ends| now < ends) =>
        {
            Ok(turn.gpu_gb)
        }
        _ => Err(NotebookError::NoSeat),
    }
}

pub(crate) async fn may_edit(
    shared: &Shared,
    state: &PluginState,
    caller: &Caller,
    lab: Uuid,
    now: OffsetDateTime,
) -> Result<(), NotebookError> {
    let view = shared
        .seats()
        .seen(caller.user().as_uuid(), lab, now)
        .await?;
    let due = sections::due_at(state.db.pool(), caller.user().as_uuid(), lab).await?;
    if editable(&view, due, now) {
        Ok(())
    } else {
        Err(NotebookError::MachineClosed(
            "This lab is past its due date, so the notebook no longer runs. Your work is kept and you can still read it."
                .to_owned(),
        ))
    }
}

pub(crate) async fn seat(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path(lab): Path<Uuid>,
) -> Result<Json<SeatStatus>, Problem> {
    Ok(Json(status(&shared, &state, &caller, lab).await?))
}

pub(crate) async fn give_back(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path(lab): Path<Uuid>,
) -> Result<Json<SeatStatus>, Problem> {
    let now = state.clock.now();
    if !shared
        .seats()
        .give_back(caller.user().as_uuid(), lab, now)
        .await
        .map_err(NotebookError::from)?
    {
        return Err(Problem::new(
            StatusCode::CONFLICT,
            "no_gpu_seat",
            "You have no GPU seat to give back right now.",
        ));
    }
    Ok(Json(status(&shared, &state, &caller, lab).await?))
}

pub(crate) async fn wait(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    Path(lab): Path<Uuid>,
) -> Result<Json<SeatStatus>, Problem> {
    let now = state.clock.now();
    if !shared
        .seats()
        .wait(caller.user().as_uuid(), lab, now)
        .await
        .map_err(NotebookError::from)?
    {
        return Err(Problem::new(
            StatusCode::CONFLICT,
            "no_spare_seat_wait",
            "You can wait for a spare seat only during your lab, when you have no turn left. For more GPU time, send a practice request.",
        ));
    }
    Ok(Json(status(&shared, &state, &caller, lab).await?))
}

async fn status(
    shared: &Shared,
    state: &PluginState,
    caller: &Caller,
    lab: Uuid,
) -> Result<SeatStatus, NotebookError> {
    let now = state.clock.now();
    let view = shared
        .seats()
        .seen(caller.user().as_uuid(), lab, now)
        .await?;
    let due = sections::due_at(state.db.pool(), caller.user().as_uuid(), lab).await?;
    let phase = phase(&view, now);
    let (switched, stopped) = follow_turn(shared, state, caller, lab, &view).await?;
    let message = stopped.map(|stopped| stop_message(stopped).to_owned());
    Ok(SeatStatus {
        phase,
        starts_at: view.turn.as_ref().map(|turn| turn.starts_at),
        ends_at: view.turn.as_ref().map(|turn| turn.ends_at),
        lab_ends_at: view.lab_ends_at,
        gpu_gb: view.turn.as_ref().map(|turn| turn.gpu_gb),
        notice_minutes: view.notice_minutes,
        editable: editable(&view, due, now),
        switched,
        stopped,
        message,
        practice_requests: PRACTICE_REQUESTS,
    })
}

async fn follow_turn(
    shared: &Shared,
    state: &PluginState,
    caller: &Caller,
    lab: Uuid,
    view: &SeatView,
) -> Result<(Option<Switched>, Option<Stopped>), NotebookError> {
    let Some(hub) = shared.hub.as_ref() else {
        return Ok((None, None));
    };
    let now = state.clock.now();
    let notebook = shared.notebook_for(caller, lab, now).await?;
    let RunsOn::Either { memory_mib } = notebook.runs_on else {
        return Ok((None, None));
    };
    let user = hub_name(caller.user())?;
    let running = hub.state(&user).await?;
    let on_gpu = sections::on_gpu(state.db.pool(), caller.user().as_uuid()).await?;
    let active = view
        .turn
        .as_ref()
        .filter(|turn| turn.state == SeatState::Active);
    if running == ServerState::Stopped {
        let reason = hub.stop_reason(&user).await?;
        if on_gpu {
            runtime::stopped(state.db.pool(), caller.user(), now).await?;
        }
        let stopped = reason.map(|reason| match reason {
            StopReason::OutOfMemory => Stopped::MemoryExceeded,
            StopReason::TimedOut => Stopped::TimedOut,
        });
        if let (Some(stopped), Some(turn)) = (stopped, view.turn.as_ref()) {
            let event = match stopped {
                Stopped::MemoryExceeded => SeatEvent::MemoryExceeded,
                Stopped::TimedOut => SeatEvent::Stopped,
            };
            shared.seats().record(turn.id, event, now).await?;
        }
        return Ok((None, stopped));
    }
    match (active, on_gpu) {
        (Some(turn), false) => {
            hub.stop(&user).await?;
            http::start_server(
                shared,
                state,
                caller,
                hub,
                lab,
                &notebook,
                (memory_mib, Some(turn.gpu_gb)),
            )
            .await?;
            Ok((Some(Switched::ToGpu), None))
        }
        (None, true) => {
            hub.stop(&user).await?;
            runtime::stopped(state.db.pool(), caller.user(), now).await?;
            http::start_server(
                shared,
                state,
                caller,
                hub,
                lab,
                &notebook,
                (memory_mib, None),
            )
            .await?;
            Ok((Some(Switched::ToCpu), None))
        }
        _ => Ok((None, None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_ports::seats::SeatTurn;
    use time::Duration;

    fn at(minute: i64) -> OffsetDateTime {
        OffsetDateTime::UNIX_EPOCH + Duration::hours(500_000) + Duration::minutes(minute)
    }

    fn view(state: Option<SeatState>, lab_ends: Option<i64>) -> SeatView {
        SeatView {
            turn: state.map(|state| SeatTurn {
                id: Uuid::nil(),
                starts_at: at(0),
                ends_at: at(30),
                state,
                gpu_gb: 6,
            }),
            lab_ends_at: lab_ends.map(at),
            waiting: false,
            notice_minutes: 5,
            editable_on_cpu_until_due: true,
        }
    }

    #[test]
    fn the_phase_follows_the_turn_then_the_lab() {
        assert_eq!(
            phase(&view(Some(SeatState::Notified), Some(60)), at(-3)),
            SeatPhase::Notified
        );
        assert_eq!(
            phase(&view(Some(SeatState::Active), Some(60)), at(1)),
            SeatPhase::Active
        );
        assert_eq!(phase(&view(None, Some(60)), at(61)), SeatPhase::Ended);
        assert_eq!(phase(&view(None, None), at(61)), SeatPhase::None);
        let waiting = SeatView {
            waiting: true,
            ..view(None, Some(60))
        };
        assert_eq!(phase(&waiting, at(10)), SeatPhase::Waiting);
    }

    #[test]
    fn work_stays_editable_on_cpu_until_the_due_date_when_the_setting_allows() {
        let ended = view(None, Some(60));
        assert!(editable(&ended, Some(at(120)), at(90)));
        assert!(!editable(&ended, Some(at(120)), at(120)));
        let strict = SeatView {
            editable_on_cpu_until_due: false,
            ..ended
        };
        assert!(!editable(&strict, Some(at(120)), at(90)));
        assert!(editable(&strict, Some(at(120)), at(30)));
    }

    #[test]
    fn kill_messages_say_only_this_student_was_affected() {
        for stopped in [Stopped::MemoryExceeded, Stopped::TimedOut] {
            assert!(stop_message(stopped).contains("only your notebook"));
        }
    }
}

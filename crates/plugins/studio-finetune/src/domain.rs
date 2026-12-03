use serde::Serialize;
use studio_compute::workload::WorkloadPhase;
use studio_plugin::UserId;
use time::OffsetDateTime;

use crate::booking::Booking;
use crate::template::BaseModel;

pub(crate) const STUDENT_SLICE_MEMORY_GIB: u32 = 24;
pub(crate) const STUDENT_MAX_PARAMETERS_MILLIONS: u32 = 1_500;

const STOPPED_BY_OWNER: &str = "Stopped at your request. Checkpoints written so far are kept.";
const STOPPED_AT_BOOKING_END: &str =
    "Stopped because the booking ended. Checkpoints written so far are kept.";
const WORKLOAD_LOST: &str = "The training job is no longer on the cluster, so the run cannot finish. Start a new run to train again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum RunScope {
    Student,
    Research,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Refusal {
    #[error(
        "That booking is not one of yours. Fine-tune runs start only inside a GPU booking you hold; book a GPU first."
    )]
    NotYourBooking,
    #[error(
        "Your booking on {slice} starts at {}. Start the run once the booking has begun.",
        clock(.starts_at)
    )]
    BookingNotStarted {
        slice: String,
        starts_at: OffsetDateTime,
    },
    #[error(
        "Your booking on {slice} ended at {}. Book another time to run a fine-tune.",
        clock(.ended_at)
    )]
    BookingEnded {
        slice: String,
        ended_at: OffsetDateTime,
    },
    #[error(
        "Students fine-tune on a {limit} GB GPU share, and {slice} is a {memory_gib} GB GPU share. Book a {limit} GB GPU share and start the run there.",
        limit = STUDENT_SLICE_MEMORY_GIB
    )]
    StudentSliceRequired { slice: String, memory_gib: u32 },
    #[error(
        "{run} is already training in this booking. Stop it or wait for it to finish before starting another run."
    )]
    BookingBusy { run: String },
    #[error(
        "{model} has {parameters_millions} million parameters; students may fine-tune models of up to {limit} million. Choose a smaller base model.",
        limit = STUDENT_MAX_PARAMETERS_MILLIONS
    )]
    ModelTooLarge {
        model: String,
        parameters_millions: u32,
    },
}

pub(crate) fn admit<'a>(
    caller: UserId,
    scope: RunScope,
    booking: Option<&'a Booking>,
    model: &BaseModel,
    now: OffsetDateTime,
) -> Result<&'a Booking, Refusal> {
    let booking = booking
        .filter(|booking| booking.holder == caller)
        .ok_or(Refusal::NotYourBooking)?;
    let slice = || booking.slice.label.clone();
    if now < booking.starts_at {
        return Err(Refusal::BookingNotStarted {
            slice: slice(),
            starts_at: booking.starts_at,
        });
    }
    if now >= booking.ends_at {
        return Err(Refusal::BookingEnded {
            slice: slice(),
            ended_at: booking.ends_at,
        });
    }
    if scope == RunScope::Student {
        if !student_may_use(booking) {
            return Err(Refusal::StudentSliceRequired {
                slice: slice(),
                memory_gib: booking.slice.memory_gib.get(),
            });
        }
        if !student_may_train(model) {
            return Err(Refusal::ModelTooLarge {
                model: model.label.clone(),
                parameters_millions: model.parameters_millions.get(),
            });
        }
    }
    Ok(booking)
}

pub(crate) fn student_may_train(model: &BaseModel) -> bool {
    model.parameters_millions.get() <= STUDENT_MAX_PARAMETERS_MILLIONS
}

pub(crate) fn student_may_use(booking: &Booking) -> bool {
    booking.slice.memory_gib.get() == STUDENT_SLICE_MEMORY_GIB
}

pub(crate) fn holds_now(booking: &Booking, holder: UserId, now: OffsetDateTime) -> bool {
    booking.holder == holder && booking.starts_at <= now && now < booking.ends_at
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "finetune_run_state", rename_all = "lowercase")]
pub(crate) enum RunState {
    Starting,
    Running,
    Succeeded,
    Failed,
    Stopped,
}

impl RunState {
    pub(crate) fn is_live(self) -> bool {
        matches!(self, Self::Starting | Self::Running)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) state: RunState,
    pub(crate) outcome: Option<String>,
    pub(crate) remove_workload: bool,
}

impl Change {
    fn to(state: RunState) -> Self {
        Self {
            state,
            outcome: None,
            remove_workload: false,
        }
    }

    fn ending(state: RunState, outcome: impl Into<String>, remove_workload: bool) -> Self {
        Self {
            state,
            outcome: Some(outcome.into()),
            remove_workload,
        }
    }
}

pub(crate) fn observe(
    state: RunState,
    workload: Option<&WorkloadPhase>,
    booking_active: bool,
) -> Option<Change> {
    if !state.is_live() {
        return None;
    }
    if !booking_active {
        return Some(Change::ending(
            RunState::Stopped,
            STOPPED_AT_BOOKING_END,
            true,
        ));
    }
    let change = match workload {
        None => Change::ending(RunState::Failed, WORKLOAD_LOST, false),
        Some(WorkloadPhase::Pending | WorkloadPhase::Terminating) => return None,
        Some(WorkloadPhase::Running) => Change::to(RunState::Running),
        Some(WorkloadPhase::Succeeded) => Change::to(RunState::Succeeded),
        Some(WorkloadPhase::Failed(reason)) => Change::ending(
            RunState::Failed,
            format!("The training job failed: {reason}"),
            false,
        ),
    };
    (change.state != state).then_some(change)
}

pub(crate) fn stop(state: RunState) -> Option<Change> {
    state
        .is_live()
        .then(|| Change::ending(RunState::Stopped, STOPPED_BY_OWNER, true))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "finetune_artefact_kind", rename_all = "snake_case")]
pub(crate) enum ArtefactKind {
    Adapter,
    Checkpoints,
}

impl ArtefactKind {
    pub(crate) fn directory(self) -> &'static str {
        match self {
            Self::Adapter => "adapter",
            Self::Checkpoints => "checkpoints",
        }
    }
}

pub(crate) fn artefacts(state: RunState) -> &'static [ArtefactKind] {
    match state {
        RunState::Succeeded => &[ArtefactKind::Adapter, ArtefactKind::Checkpoints],
        RunState::Failed | RunState::Stopped => &[ArtefactKind::Checkpoints],
        RunState::Starting | RunState::Running => &[],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "finetune_metric", rename_all = "snake_case")]
pub(crate) enum Metric {
    GpuMemoryUsedBytes,
    GpuUtilisationPercent,
}

fn clock(at: &OffsetDateTime) -> String {
    format!("{:02}:{:02} UTC on {}", at.hour(), at.minute(), at.date())
}

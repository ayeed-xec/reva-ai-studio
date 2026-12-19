use serde::Serialize;
use studio_compute::workload::WorkloadPhase;
use studio_plugin::UserId;
use time::OffsetDateTime;

use crate::booking::Booking;

const STOPPED_BY_OWNER: &str = "Stopped at your request. Checkpoints written so far are kept.";
const LEFT_THE_QUEUE: &str = "Taken out of the queue at your request before it started.";
const STOPPED_AT_BOOKING_END: &str =
    "Stopped because the booking ended. Checkpoints written so far are kept.";
const NEVER_STARTED_IN_BOOKING: &str = "The run never started before the booking ended: the GPU or a storage folder it needs was not available. Nothing was trained; start it again in your next booking.";
const NEVER_GOT_A_GPU: &str = "The run waited 30 minutes for the GPU or a storage folder it needs and never started, so it was stopped. Start it again once the GPU is free.";
pub(crate) const LONGEST_START: time::Duration = time::Duration::minutes(30);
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
        "{run} is already training in this booking. Stop it or wait for it to finish before starting another run."
    )]
    BookingBusy { run: String },
    #[error(
        "{model} is too big for the class GPU with these settings: it needs about {needs_gb} GB and a class run may use up to {budget_gb} GB. Choose a smaller model, a shorter sequence length or a smaller micro-batch."
    )]
    TooBigForClassGpu {
        model: String,
        needs_gb: String,
        budget_gb: String,
    },
    #[error(
        "{run} is still waiting or training. You can run one fine-tune at a time; stop it or wait for it to finish first."
    )]
    ClassRunActive { run: String },
    #[error(
        "You have used all {daily} of today's fine-tune minutes on the class GPU. They come back at midnight."
    )]
    NoMinutesLeft { daily: u32 },
    #[error(
        "Researchers fine-tune inside their GPU bookings. Choose one of your bookings to start the run."
    )]
    ResearchInBooking,
    #[error(
        "aiDAPTIV runs are for researchers. Use a class fine-tune run, or ask the AI Lab administrators for researcher access."
    )]
    AidaptivForResearchers,
    #[error(
        "All {total} aiDAPTIV SSD slots are in use by other runs and sessions. Try again when one finishes, or use the Standard engine for a smaller model."
    )]
    OffloadFull { total: usize },
    #[error(
        "None of your fine-tune runs has that id, so there is nothing to continue from. Choose one of your finished runs."
    )]
    NotYourRun,
    #[error(
        "{run} has not finished successfully, so it has no adapter to continue from. Choose a run that finished."
    )]
    RunNotFinished { run: String },
    #[error(
        "{run} trained a {template} adapter. Continue it with the same template, or start a new adapter."
    )]
    OtherTemplate { run: String, template: &'static str },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "finetune_engine", rename_all = "lowercase")]
pub(crate) enum Engine {
    #[default]
    Standard,
    Aidaptiv,
}

pub(crate) fn admit(
    caller: UserId,
    booking: Option<&Booking>,
    now: OffsetDateTime,
) -> Result<&Booking, Refusal> {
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
    Ok(booking)
}

pub(crate) fn holds_now(booking: &Booking, holder: UserId, now: OffsetDateTime) -> bool {
    booking.holder == holder && booking.starts_at <= now && now < booking.ends_at
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "finetune_run_state", rename_all = "lowercase")]
pub(crate) enum RunState {
    Waiting,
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
    waited: time::Duration,
) -> Option<Change> {
    if !state.is_live() {
        return None;
    }
    if !booking_active
        && state == RunState::Starting
        && matches!(workload, None | Some(WorkloadPhase::Pending))
    {
        return Some(Change::ending(
            RunState::Stopped,
            NEVER_STARTED_IN_BOOKING,
            true,
        ));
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
        Some(WorkloadPhase::Pending) if state == RunState::Starting && waited >= LONGEST_START => {
            Change::ending(RunState::Failed, NEVER_GOT_A_GPU, true)
        }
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
    match state {
        RunState::Waiting => Some(Change::ending(RunState::Stopped, LEFT_THE_QUEUE, false)),
        RunState::Starting | RunState::Running => {
            Some(Change::ending(RunState::Stopped, STOPPED_BY_OWNER, true))
        }
        RunState::Succeeded | RunState::Failed | RunState::Stopped => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "finetune_artefact_kind", rename_all = "snake_case")]
pub(crate) enum ArtefactKind {
    Adapter,
    Checkpoints,
    Weights,
}

impl ArtefactKind {
    pub(crate) fn directory(self) -> &'static str {
        match self {
            Self::Adapter => "adapter",
            Self::Checkpoints => "checkpoints",
            Self::Weights => "weights",
        }
    }
}

pub(crate) fn artefacts(state: RunState) -> &'static [ArtefactKind] {
    match state {
        RunState::Succeeded => &[ArtefactKind::Adapter, ArtefactKind::Checkpoints],
        RunState::Failed | RunState::Stopped => &[ArtefactKind::Checkpoints],
        RunState::Waiting | RunState::Starting | RunState::Running => &[],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "finetune_metric", rename_all = "snake_case")]
pub(crate) enum Metric {
    GpuMemoryUsedBytes,
    GpuUtilisationPercent,
    TrainingLoss,
    TrainingStep,
}

fn clock(at: &OffsetDateTime) -> String {
    format!("{:02}:{:02} UTC on {}", at.hour(), at.minute(), at.date())
}

//! GPU seats of a lab: the planner's turns as a student's notebook sees them.

use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;
use uuid::Uuid;

/// Where a student's GPU turn is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeatState {
    /// Booked and not yet near.
    Planned,
    /// The student has been told the turn starts soon.
    Notified,
    /// The seat is the student's now: the notebook may run on the GPU.
    Active,
}

/// One GPU turn of one student.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeatTurn {
    /// The turn id.
    pub id: Uuid,
    /// When the turn starts.
    pub starts_at: OffsetDateTime,
    /// When the turn ends and the notebook goes back to CPU.
    pub ends_at: OffsetDateTime,
    /// Where the turn is.
    pub state: SeatState,
    /// GPU memory the seat gives, in gigabytes.
    pub gpu_gb: u16,
}

/// What a student's notebook knows about GPU seats for one lab.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeatView {
    /// The live turn now or next, if any.
    pub turn: Option<SeatTurn>,
    /// When GPU access for the lab ends, if the lab is booked.
    pub lab_ends_at: Option<OffsetDateTime>,
    /// Whether the student is waiting for a spare seat.
    pub waiting: bool,
    /// Minutes of notice before a turn.
    pub notice_minutes: u32,
    /// Whether work stays editable on CPU until the due date after the lab ends.
    pub editable_on_cpu_until_due: bool,
}

/// What happened to a seat, recorded for the mentor and reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeatEvent {
    /// The student's code used more GPU memory than the seat holds.
    MemoryExceeded,
    /// The student's code ran past the execution limit and was stopped.
    Stopped,
}

/// Why seats could not be read or changed.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("GPU seats could not be read, try again: {0}")]
pub struct SeatsError(pub String);

/// Reads and changes a student's GPU seat for a lab.
#[async_trait]
pub trait Seats: Send + Sync {
    /// The student's seat for `lab`, recording that the notebook is open now.
    async fn seen(
        &self,
        student: Uuid,
        lab: Uuid,
        now: OffsetDateTime,
    ) -> Result<SeatView, SeatsError>;

    /// Whether the student holds an active GPU seat for `lab` now, without recording a visit.
    async fn holds_active(
        &self,
        student: Uuid,
        lab: Uuid,
        now: OffsetDateTime,
    ) -> Result<bool, SeatsError>;

    /// Gives the active seat back early. Returns whether there was one.
    async fn give_back(
        &self,
        student: Uuid,
        lab: Uuid,
        now: OffsetDateTime,
    ) -> Result<bool, SeatsError>;

    /// Puts a student without a live turn on the waiting list for a spare seat.
    async fn wait(&self, student: Uuid, lab: Uuid, now: OffsetDateTime)
    -> Result<bool, SeatsError>;

    /// Records what happened to a turn.
    async fn record(
        &self,
        turn: Uuid,
        event: SeatEvent,
        now: OffsetDateTime,
    ) -> Result<(), SeatsError>;
}

/// Seats for a host with no planner: no lab is booked, so no GPU turn exists.
pub struct NoSeats;

#[async_trait]
impl Seats for NoSeats {
    async fn seen(
        &self,
        _student: Uuid,
        _lab: Uuid,
        _now: OffsetDateTime,
    ) -> Result<SeatView, SeatsError> {
        Ok(SeatView {
            notice_minutes: 5,
            editable_on_cpu_until_due: true,
            ..SeatView::default()
        })
    }

    async fn holds_active(
        &self,
        _student: Uuid,
        _lab: Uuid,
        _now: OffsetDateTime,
    ) -> Result<bool, SeatsError> {
        Ok(false)
    }

    async fn give_back(
        &self,
        _student: Uuid,
        _lab: Uuid,
        _now: OffsetDateTime,
    ) -> Result<bool, SeatsError> {
        Ok(false)
    }

    async fn wait(
        &self,
        _student: Uuid,
        _lab: Uuid,
        _now: OffsetDateTime,
    ) -> Result<bool, SeatsError> {
        Ok(false)
    }

    async fn record(
        &self,
        _turn: Uuid,
        _event: SeatEvent,
        _now: OffsetDateTime,
    ) -> Result<(), SeatsError> {
        Ok(())
    }
}

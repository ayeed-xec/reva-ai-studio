use std::collections::HashMap;

use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::aidaptiv::{AidaptivRow, BookingKind};
use crate::domain::booking::Booking;
use crate::domain::lending::Loan;
use crate::domain::lifecycle::{BookingState, Ending, Stage, check_in_closes};
use crate::domain::names::{BookingId, Minutes, Pool, SliceId};
use crate::domain::slot::TimeSlot;

#[derive(Serialize)]
pub struct LoanNote {
    lender_pool: Pool,
    #[serde(with = "time::serde::rfc3339::option")]
    notice_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    stops_at: Option<OffsetDateTime>,
}

#[derive(Serialize)]
pub struct BookingView {
    id: BookingId,
    pool: Pool,
    state: BookingState,
    slice_id: Option<SliceId>,
    #[serde(with = "time::serde::rfc3339::option")]
    starts_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    ends_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    check_in_closes_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    checked_in_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    session_started_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    ended_at: Option<OffsetDateTime>,
    minutes_held: Option<Minutes>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    loan: Option<LoanNote>,
    kind: BookingKind,
    connect_command: Option<String>,
    session_note: Option<String>,
}

impl BookingView {
    #[must_use]
    pub fn fine_tuning(self, row: Option<&AidaptivRow>, connect: Option<String>) -> Self {
        let Some(row) = row else {
            return self;
        };
        let live = matches!(self.state, BookingState::Active);
        Self {
            kind: BookingKind::Aidaptiv,
            connect_command: connect.filter(|_| live),
            session_note: row.problem.clone().filter(|_| live),
            ..self
        }
    }

    #[must_use]
    pub fn lent_by(self, loan: Option<&Loan>) -> Self {
        Self {
            loan: loan.map(|loan| LoanNote {
                lender_pool: loan.lender_pool,
                notice_at: loan.stage.noticed_at(),
                stops_at: loan.stage.stops_at(),
            }),
            ..self
        }
    }
}

impl From<&Booking> for BookingView {
    fn from(booking: &Booking) -> Self {
        let slot = booking.stage.slot();
        let milestones = booking.stage.milestones();
        Self {
            id: booking.id,
            pool: booking.pool,
            state: booking.stage.state(),
            slice_id: booking.slice.clone(),
            starts_at: slot.map(TimeSlot::start),
            ends_at: slot.map(TimeSlot::end),
            check_in_closes_at: match booking.stage {
                Stage::Confirmed(slot) => Some(check_in_closes(slot)),
                _ => None,
            },
            checked_in_at: milestones.checked_in_at,
            session_started_at: milestones.session_started_at,
            ended_at: milestones.ended_at,
            minutes_held: booking.stage.ending().map(Ending::held),
            created_at: booking.created_at,
            loan: None,
            kind: BookingKind::Gpu,
            connect_command: None,
            session_note: session_note(booking.stage).map(str::to_owned),
        }
    }
}

pub const WAITING_FOR_A_SHARE: &str =
    "Your session starts as soon as a GPU share is free. You are not charged until it is running.";
pub const SESSION_DOWN: &str = "Your session stopped, so the studio is starting it again. You are not charged until it is back.";

fn session_note(stage: Stage) -> Option<&'static str> {
    match stage {
        Stage::Active(_, session) if session.started_at.is_none() => Some(WAITING_FOR_A_SHARE),
        Stage::Active(_, session) if session.lost_at.is_some() => Some(SESSION_DOWN),
        _ => None,
    }
}

#[derive(Serialize)]
pub struct LoanView {
    booking_id: BookingId,
    borrower_name: String,
    borrower_pool: Pool,
    lender_pool: Pool,
    slice_id: SliceId,
    #[serde(with = "time::serde::rfc3339")]
    starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    notice_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    stops_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    ended_at: Option<OffsetDateTime>,
}

impl LoanView {
    pub fn new(loan: &Loan, names: &HashMap<Uuid, String>) -> Self {
        let borrower = loan.borrower.as_uuid();
        Self {
            booking_id: loan.booking,
            borrower_name: names
                .get(&borrower)
                .cloned()
                .unwrap_or_else(|| borrower.to_string()),
            borrower_pool: loan.borrower_pool,
            lender_pool: loan.lender_pool,
            slice_id: loan.slice.clone(),
            starts_at: loan.starts_at,
            notice_at: loan.stage.noticed_at(),
            stops_at: loan.stage.stops_at(),
            ended_at: loan.stage.ended_at(),
        }
    }
}

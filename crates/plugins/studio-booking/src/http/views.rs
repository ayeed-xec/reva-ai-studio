use serde::Serialize;
use time::OffsetDateTime;

use crate::domain::booking::Booking;
use crate::domain::lifecycle::{BookingState, Ending, Stage, check_in_closes};
use crate::domain::names::{BookingId, Minutes, Pool, SliceId};
use crate::domain::slot::TimeSlot;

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
        }
    }
}

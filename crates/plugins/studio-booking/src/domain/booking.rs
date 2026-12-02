use studio_plugin::UserId;
use time::OffsetDateTime;

use super::lifecycle::Stage;
use super::names::{BookingId, Minutes, Pool, SliceId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Booking {
    pub id: BookingId,
    pub holder: UserId,
    pub pool: Pool,
    pub slice: Option<SliceId>,
    pub stage: Stage,
    pub charged: bool,
    pub created_at: OffsetDateTime,
}

impl Booking {
    pub fn commitment(&self) -> Minutes {
        match self.stage {
            Stage::Confirmed(slot) | Stage::Active(slot, _) => slot.minutes(),
            Stage::Completed(_, ending) | Stage::Reclaimed(_, ending) if !self.charged => {
                ending.held()
            }
            _ => Minutes::ZERO,
        }
    }
}

pub fn committed<'a>(bookings: impl IntoIterator<Item = &'a Booking>) -> Minutes {
    bookings.into_iter().fold(Minutes::ZERO, |total, booking| {
        total.saturating_add(booking.commitment())
    })
}

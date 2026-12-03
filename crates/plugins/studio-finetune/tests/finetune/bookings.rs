use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use studio_finetune::booking::{Booking, BookingId, Bookings, BookingsError};
use studio_plugin::UserId;
use time::OffsetDateTime;

#[derive(Default)]
pub struct InMemoryBookings {
    ledger: Mutex<Ledger>,
}

#[derive(Default)]
struct Ledger {
    bookings: Vec<Booking>,
    closed: Vec<BookingId>,
    outage: Option<String>,
}

impl InMemoryBookings {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, booking: Booking) {
        self.lock().bookings.push(booking);
    }

    pub fn closed_sessions(&self) -> Vec<BookingId> {
        self.lock().closed.clone()
    }

    pub fn fail_every_call(&self, reason: impl Into<String>) {
        self.lock().outage = Some(reason.into());
    }

    fn lock(&self) -> MutexGuard<'_, Ledger> {
        self.ledger.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn admit(&self) -> Result<MutexGuard<'_, Ledger>, BookingsError> {
        let ledger = self.lock();
        match &ledger.outage {
            Some(reason) => Err(BookingsError::Unavailable(reason.clone())),
            None => Ok(ledger),
        }
    }
}

#[async_trait]
impl Bookings for InMemoryBookings {
    async fn booking(&self, id: BookingId) -> Result<Option<Booking>, BookingsError> {
        Ok(self
            .admit()?
            .bookings
            .iter()
            .find(|booking| booking.id == id)
            .cloned())
    }

    async fn active_for(
        &self,
        holder: UserId,
        now: OffsetDateTime,
    ) -> Result<Vec<Booking>, BookingsError> {
        Ok(self
            .admit()?
            .bookings
            .iter()
            .filter(|booking| {
                booking.holder == holder && booking.starts_at <= now && now < booking.ends_at
            })
            .cloned()
            .collect())
    }

    async fn close_session(&self, id: BookingId) -> Result<(), BookingsError> {
        self.admit()?.closed.push(id);
        Ok(())
    }
}

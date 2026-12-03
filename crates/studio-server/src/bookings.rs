use async_trait::async_trait;
use sqlx::PgPool;
use studio_compute::names::ResourceName;
use studio_finetune::booking::{Booking, BookingId, Bookings, BookingsError};
use studio_plugin::UserId;
use studio_queue::bookings::{BookedShares, BookingsUnavailable};
use time::OffsetDateTime;

use crate::store;

pub struct PgBookings {
    pool: PgPool,
}

impl PgBookings {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl Bookings for PgBookings {
    async fn booking(&self, id: BookingId) -> Result<Option<Booking>, BookingsError> {
        store::booking(&self.pool, id).await
    }

    async fn active_for(
        &self,
        holder: UserId,
        now: OffsetDateTime,
    ) -> Result<Vec<Booking>, BookingsError> {
        store::active_for(&self.pool, holder, now).await
    }
}

#[async_trait]
impl BookedShares for PgBookings {
    async fn due_without_session(
        &self,
        resource: &ResourceName,
        now: OffsetDateTime,
    ) -> Result<u32, BookingsUnavailable> {
        store::due_without_session(&self.pool, resource, now).await
    }
}

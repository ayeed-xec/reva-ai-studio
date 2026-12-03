use std::sync::Arc;

use async_trait::async_trait;
use sqlx::PgPool;
use studio_booking::sessions::{self, SessionTemplate};
use studio_compute::names::ResourceName;
use studio_compute::provider::ComputeProvider;
use studio_finetune::booking::{Booking, BookingId, Bookings, BookingsError};
use studio_plugin::UserId;
use studio_queue::bookings::{BookedShares, BookingsUnavailable};
use time::OffsetDateTime;

use crate::store;

pub struct PgBookings {
    pool: PgPool,
    sessions: Option<(Arc<dyn ComputeProvider>, SessionTemplate)>,
}

impl PgBookings {
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            sessions: None,
        }
    }

    #[must_use]
    pub fn closing_sessions(
        mut self,
        compute: Arc<dyn ComputeProvider>,
        template: SessionTemplate,
    ) -> Self {
        self.sessions = Some((compute, template));
        self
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

    async fn close_session(&self, id: BookingId) -> Result<(), BookingsError> {
        let Some((compute, template)) = &self.sessions else {
            return Ok(());
        };
        let booking = studio_booking::domain::names::BookingId::from_uuid(id.as_uuid());
        sessions::stop(compute.as_ref(), template, booking)
            .await
            .map_err(|error| BookingsError::Unavailable(error.to_string()))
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

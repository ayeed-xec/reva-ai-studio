use std::sync::Arc;

use async_trait::async_trait;
use sqlx::PgPool;
use studio_booking::sessions::SessionTemplate;
use studio_compute::names::ResourceName;
use studio_compute::provider::ComputeProvider;
use studio_finetune::booking::{Booking, BookingId, Bookings, BookingsError};
use studio_models::booking as models;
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
        studio_booking::service::close_session(
            &self.pool,
            compute.as_ref(),
            template,
            booking,
            OffsetDateTime::now_utc(),
        )
        .await
        .map_err(|error| BookingsError::Unavailable(error.to_string()))
    }
}

#[async_trait]
impl BookedShares for PgBookings {
    async fn booked_between(
        &self,
        resource: &ResourceName,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Result<u32, BookingsUnavailable> {
        store::booked_between(&self.pool, resource, from, to).await
    }
}

fn for_models(booking: Booking) -> models::Booking {
    models::Booking {
        id: booking.id.as_uuid(),
        holder: booking.holder,
        starts_at: booking.starts_at,
        ends_at: booking.ends_at,
        slice: booking.slice.label,
        node: booking.slice.device.node,
        resource: booking.slice.resource,
        memory_gib: booking.slice.memory_gib,
    }
}

fn models_error(error: BookingsError) -> models::BookingsError {
    match error {
        BookingsError::Unavailable(reason) => models::BookingsError::Unavailable(reason),
    }
}

#[async_trait]
impl models::Bookings for PgBookings {
    async fn booking(
        &self,
        id: uuid::Uuid,
    ) -> Result<Option<models::Booking>, models::BookingsError> {
        Bookings::booking(self, BookingId::from_uuid(id))
            .await
            .map(|found| found.map(for_models))
            .map_err(models_error)
    }

    async fn active_for(
        &self,
        holder: UserId,
        now: OffsetDateTime,
    ) -> Result<Vec<models::Booking>, models::BookingsError> {
        Bookings::active_for(self, holder, now)
            .await
            .map(|found| found.into_iter().map(for_models).collect())
            .map_err(models_error)
    }

    async fn close_session(&self, id: uuid::Uuid) -> Result<(), models::BookingsError> {
        Bookings::close_session(self, BookingId::from_uuid(id))
            .await
            .map_err(models_error)
    }
}

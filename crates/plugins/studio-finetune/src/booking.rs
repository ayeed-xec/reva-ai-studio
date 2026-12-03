use std::num::NonZeroU32;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use studio_compute::names::ResourceName;
use studio_plugin::UserId;
use studio_ports::gpu::GpuDevice;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BookingId(Uuid);

impl BookingId {
    pub const fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }

    pub const fn as_uuid(self) -> Uuid {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Booking {
    pub id: BookingId,
    pub holder: UserId,
    pub starts_at: OffsetDateTime,
    pub ends_at: OffsetDateTime,
    pub slice: BookedSlice,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookedSlice {
    pub label: String,
    pub device: GpuDevice,
    pub resource: ResourceName,
    pub memory_gib: NonZeroU32,
}

#[async_trait]
pub trait Bookings: Send + Sync {
    async fn booking(&self, id: BookingId) -> Result<Option<Booking>, BookingsError>;

    async fn active_for(
        &self,
        holder: UserId,
        now: OffsetDateTime,
    ) -> Result<Vec<Booking>, BookingsError>;

    async fn close_session(&self, id: BookingId) -> Result<(), BookingsError>;
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BookingsError {
    #[error("the GPU bookings could not be read ({0})")]
    Unavailable(String),
}

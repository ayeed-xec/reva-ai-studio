use std::num::NonZeroU32;

use async_trait::async_trait;
use studio_compute::names::ResourceName;
use studio_plugin::UserId;
use studio_ports::gpu::NodeName;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Booking {
    pub id: Uuid,
    pub holder: UserId,
    pub starts_at: OffsetDateTime,
    pub ends_at: OffsetDateTime,
    pub slice: String,
    pub node: NodeName,
    pub resource: ResourceName,
    pub memory_gib: NonZeroU32,
}

impl Booking {
    pub(crate) fn held_by(&self, person: UserId, now: OffsetDateTime) -> bool {
        self.holder == person && self.starts_at <= now && now < self.ends_at
    }
}

#[async_trait]
pub trait Bookings: Send + Sync {
    async fn booking(&self, id: Uuid) -> Result<Option<Booking>, BookingsError>;

    async fn active_for(
        &self,
        holder: UserId,
        now: OffsetDateTime,
    ) -> Result<Vec<Booking>, BookingsError>;

    async fn close_session(&self, id: Uuid) -> Result<(), BookingsError>;
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BookingsError {
    #[error("the GPU bookings could not be read ({0})")]
    Unavailable(String),
}

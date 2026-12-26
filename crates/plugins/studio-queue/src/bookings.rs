use async_trait::async_trait;
use studio_compute::names::ResourceName;
use time::OffsetDateTime;
use uuid::Uuid;

#[async_trait]
pub trait BookedShares: Send + Sync {
    async fn booked_between(
        &self,
        resource: &ResourceName,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Result<u32, BookingsUnavailable>;

    async fn gpu_minutes_left(&self, holder: Uuid) -> Result<u32, BookingsUnavailable>;
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the GPU bookings could not be read ({0})")]
pub struct BookingsUnavailable(pub String);

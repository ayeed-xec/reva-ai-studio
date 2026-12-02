use std::error::Error;
use std::num::NonZeroU32;

use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};
use studio_compute::names::ResourceName;
use studio_finetune::booking::{BookedSlice, Booking, BookingId, BookingsError};
use studio_plugin::UserId;
use studio_ports::gpu::{GpuDevice, NodeName};
use time::OffsetDateTime;
use uuid::Uuid;

const LIVE_BOOKINGS: &str = "SELECT b.id, b.user_id, b.starts_at, b.ends_at, s.id AS slice, \
    s.node, s.gpu_index, s.mig_instance, s.resource, s.size_gb \
    FROM booking_bookings b JOIN booking_slices s ON s.id = b.slice_id \
    WHERE b.state IN ('confirmed', 'active')";

pub async fn booking(pool: &PgPool, id: BookingId) -> Result<Option<Booking>, BookingsError> {
    let row = sqlx::query(&format!("{LIVE_BOOKINGS} AND b.id = $1"))
        .bind(id.as_uuid())
        .fetch_optional(pool)
        .await
        .map_err(unavailable)?;
    row.as_ref().map(decode).transpose().map_err(unavailable)
}

pub async fn active_for(
    pool: &PgPool,
    holder: UserId,
    now: OffsetDateTime,
) -> Result<Vec<Booking>, BookingsError> {
    let rows = sqlx::query(&format!(
        "{LIVE_BOOKINGS} AND b.user_id = $1 AND b.starts_at <= $2 AND $2 < b.ends_at \
         ORDER BY b.starts_at"
    ))
    .bind(holder.as_uuid())
    .bind(now)
    .fetch_all(pool)
    .await
    .map_err(unavailable)?;
    rows.iter()
        .map(decode)
        .collect::<Result<_, _>>()
        .map_err(unavailable)
}

fn unavailable(error: impl std::fmt::Display) -> BookingsError {
    BookingsError::Unavailable(error.to_string())
}

fn decode(row: &PgRow) -> Result<Booking, Box<dyn Error>> {
    let node = NodeName::new(row.try_get::<String, _>("node")?)?;
    let index = u32::try_from(row.try_get::<i32, _>("gpu_index")?)?;
    let instance = row
        .try_get::<Option<i32>, _>("mig_instance")?
        .map(u32::try_from)
        .transpose()?;
    let device = match instance {
        Some(instance) => GpuDevice::mig(node, index, instance),
        None => GpuDevice::whole(node, index),
    };
    Ok(Booking {
        id: BookingId::from_uuid(row.try_get::<Uuid, _>("id")?),
        holder: UserId::from_uuid(row.try_get::<Uuid, _>("user_id")?),
        starts_at: row.try_get("starts_at")?,
        ends_at: row.try_get("ends_at")?,
        slice: BookedSlice {
            label: row.try_get("slice")?,
            device,
            resource: ResourceName::new(row.try_get::<String, _>("resource")?)?,
            memory_gib: NonZeroU32::try_from(u32::try_from(row.try_get::<i32, _>("size_gb")?)?)?,
        },
    })
}

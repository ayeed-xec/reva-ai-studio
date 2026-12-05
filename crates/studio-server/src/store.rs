use std::error::Error;
use std::num::NonZeroU32;

use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};
use studio_compute::names::ResourceName;
use studio_finetune::booking::{BookedSlice, Booking, BookingId, BookingsError};
use studio_notebooks::{LabCode, LabNotebook, RunsOn, ShelfError};
use studio_plugin::UserId;
use studio_ports::blobs::BlobKey;
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_queue::bookings::BookingsUnavailable;
use time::OffsetDateTime;
use uuid::Uuid;

const LIVE_BOOKINGS: &str = "SELECT b.id, b.user_id, b.starts_at, b.ends_at, s.id AS slice, \
    s.node, s.gpu_index, s.mig_instance, s.resource, s.size_gb \
    FROM booking_bookings b JOIN booking_slices s ON s.id = b.slice_id \
    WHERE b.state IN ('confirmed', 'active')";

pub async fn trace_people(
    pool: &PgPool,
    user: Uuid,
) -> Result<(Option<String>, Option<String>), sqlx::Error> {
    sqlx::query_as(
        "SELECT \
           (SELECT string_agg(DISTINCT r.key, ',' ORDER BY r.key) FROM role_assignments a \
              JOIN roles r ON r.id = a.role_id \
             WHERE a.user_id = $1 AND (a.expires_at IS NULL OR a.expires_at > now())), \
           (SELECT string_agg(DISTINCT c.name, ',' ORDER BY c.name) FROM users u \
              JOIN people_enrolments e ON lower(e.email) = lower(u.email) \
              JOIN people_cohorts c ON c.id = e.cohort_id \
             WHERE u.id = $1)",
    )
    .bind(user)
    .fetch_one(pool)
    .await
}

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

pub async fn booked_between(
    pool: &PgPool,
    resource: &ResourceName,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<u32, BookingsUnavailable> {
    let due: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM booking_bookings b JOIN booking_slices s ON s.id = b.slice_id \
         WHERE (b.state = 'confirmed' OR (b.state = 'active' AND b.session_started_at IS NULL)) \
         AND s.resource = $1 AND b.starts_at < $3 AND b.ends_at > $2",
    )
    .bind(resource.as_str())
    .bind(from)
    .bind(to)
    .fetch_one(pool)
    .await
    .map_err(|error| BookingsUnavailable(error.to_string()))?;
    Ok(u32::try_from(due).unwrap_or(u32::MAX))
}

pub async fn open_notebook(
    pool: &PgPool,
    lab: Uuid,
    now: OffsetDateTime,
) -> Result<Option<LabNotebook>, ShelfError> {
    let row = sqlx::query(
        "SELECT l.slug, l.title, v.number, v.runtime::text AS runtime, v.memory_mb, \
         g.assignment_id AS grading_assignment \
         FROM labs_assignments a \
         JOIN labs_labs l ON l.id = a.lab_id \
         JOIN labs_versions v ON v.lab_id = a.lab_id AND v.number = a.version \
         LEFT JOIN grading_assignments g ON g.assignment_id = a.id \
         WHERE a.lab_id = $1 AND a.opens_at <= $2 \
         ORDER BY a.opens_at DESC LIMIT 1",
    )
    .bind(lab)
    .bind(now)
    .fetch_optional(pool)
    .await
    .map_err(|error| ShelfError(error.to_string()))?;
    if let Some(row) = row {
        return decode_notebook(lab, &row)
            .map(Some)
            .map_err(|error| ShelfError(error.to_string()));
    }
    let trial = sqlx::query(
        "SELECT slug, title, runtime::text AS runtime, memory_mb FROM labs_trials \
         WHERE id = $1 AND started_at > $2 - interval '1 day'",
    )
    .bind(lab)
    .bind(now)
    .fetch_optional(pool)
    .await
    .map_err(|error| ShelfError(error.to_string()))?;
    trial
        .as_ref()
        .map(|row| decode_trial(lab, row))
        .transpose()
        .map_err(|error| ShelfError(error.to_string()))
}

fn runs_on(row: &PgRow) -> Result<RunsOn, Box<dyn Error>> {
    Ok(
        match (
            row.try_get::<String, _>("runtime")?.as_str(),
            row.try_get::<Option<i32>, _>("memory_mb")?,
        ) {
            ("server", Some(memory)) => RunsOn::Server {
                memory_mib: NonZeroU32::try_from(u32::try_from(memory)?)?,
            },
            _ => RunsOn::Browser,
        },
    )
}

fn decode_trial(trial: Uuid, row: &PgRow) -> Result<LabNotebook, Box<dyn Error>> {
    let slug = row.try_get::<String, _>("slug")?;
    Ok(LabNotebook {
        code: LabCode::new(slug.to_ascii_lowercase().replace('_', "-"))?,
        title: format!("Trial: {}", row.try_get::<String, _>("title")?),
        runs_on: runs_on(row)?,
        files: BlobKey::new(format!("trials/{trial}/files"))?,
        grading_assignment: None,
    })
}

pub async fn batches_taking(pool: &PgPool, lab: Uuid) -> Result<Vec<Uuid>, ShelfError> {
    sqlx::query_scalar("SELECT DISTINCT cohort_id FROM labs_assignments WHERE lab_id = $1")
        .bind(lab)
        .fetch_all(pool)
        .await
        .map_err(|error| ShelfError(error.to_string()))
}

fn decode_notebook(lab: Uuid, row: &PgRow) -> Result<LabNotebook, Box<dyn Error>> {
    let version: i32 = row.try_get("number")?;
    Ok(LabNotebook {
        code: LabCode::new(row.try_get::<String, _>("slug")?.to_ascii_lowercase())?,
        title: row.try_get("title")?,
        runs_on: runs_on(row)?,
        files: BlobKey::new(format!("labs/{}/v{version}", lab.simple()))?,
        grading_assignment: row.try_get("grading_assignment")?,
    })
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

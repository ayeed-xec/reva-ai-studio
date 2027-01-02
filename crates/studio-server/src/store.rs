use std::error::Error;
use std::num::NonZeroU32;

use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};
use studio_booking::domain::cards::{Card, Size};
use studio_compute::names::ResourceName;
use studio_finetune::booking::{BookedSlice, Booking, BookingId, BookingsError};
use studio_notebooks::{
    ClassGpu, GpuShare, LabBrief, LabCode, LabNotebook, LabPlan, PlannedSection, RunsOn, ShelfError,
};
use studio_plugin::UserId;
use studio_ports::blobs::BlobKey;
use studio_ports::datasets::DatasetSlug;
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_queue::bookings::BookingsUnavailable;
use time::OffsetDateTime;
use uuid::Uuid;

const LIVE_BOOKINGS: &str = "SELECT b.id, b.user_id, b.starts_at, b.ends_at, s.id AS slice, \
    s.node, s.gpu_index, s.mig_instance, s.resource, s.size_gb \
    FROM booking_bookings b JOIN booking_slices s ON s.id = b.slice_id \
    WHERE b.state IN ('confirmed', 'active')";

const LENT_HOLDS: &str = "SELECT h.id, h.user_id, h.starts_at, h.ends_at, h.card_id, \
    h.size AS size \
    FROM booking_card_holds h JOIN booking_cards c ON c.id = h.card_id \
    WHERE h.ended_at IS NULL AND NOT h.lab AND c.state = 'lent' AND c.layout = h.size";

pub async fn card_booking(
    pool: &PgPool,
    cards: &[Card],
    id: BookingId,
) -> Result<Option<Booking>, BookingsError> {
    let row = sqlx::query(&format!("{LENT_HOLDS} AND h.id = $1"))
        .bind(id.as_uuid())
        .fetch_optional(pool)
        .await
        .map_err(unavailable)?;
    match row {
        Some(row) => decode_hold(&row, cards).map_err(unavailable),
        None => Ok(None),
    }
}

pub async fn card_bookings_for(
    pool: &PgPool,
    cards: &[Card],
    holder: UserId,
    now: OffsetDateTime,
) -> Result<Vec<Booking>, BookingsError> {
    let rows = sqlx::query(&format!(
        "{LENT_HOLDS} AND h.user_id = $1 AND h.starts_at <= $2 AND $2 < h.ends_at \
         ORDER BY h.starts_at"
    ))
    .bind(holder.as_uuid())
    .bind(now)
    .fetch_all(pool)
    .await
    .map_err(unavailable)?;
    rows.iter()
        .filter_map(|row| decode_hold(row, cards).transpose())
        .collect::<Result<_, _>>()
        .map_err(unavailable)
}

fn decode_hold(row: &PgRow, cards: &[Card]) -> Result<Option<Booking>, Box<dyn Error>> {
    let card_id: String = row.try_get("card_id")?;
    let Some(card) = cards.iter().find(|card| card.id.as_str() == card_id) else {
        return Ok(None);
    };
    let size: Size = row.try_get("size")?;
    Ok(Some(Booking {
        id: BookingId::from_uuid(row.try_get::<Uuid, _>("id")?),
        holder: UserId::from_uuid(row.try_get::<Uuid, _>("user_id")?),
        starts_at: row.try_get("starts_at")?,
        ends_at: row.try_get("ends_at")?,
        slice: crate::bookings::card_slice(card, size)?,
    }))
}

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
    batches: &[Uuid],
    now: OffsetDateTime,
) -> Result<Option<LabNotebook>, ShelfError> {
    let row = sqlx::query(
        "SELECT l.slug, l.title, v.number, v.runtime::text AS runtime, v.memory_mb, \
         g.assignment_id AS grading_assignment, \
         lv.manifest -> 'dataset' ->> 'library_slug' AS dataset, \
         COALESCE(lv.manifest ->> 'objective', l.summary) AS objective, \
         ARRAY(SELECT jsonb_array_elements_text(CASE WHEN jsonb_typeof(lv.manifest -> 'steps') = 'array' THEN lv.manifest -> 'steps' ELSE '[]'::jsonb END)) AS steps \
         FROM labs_assignments a \
         JOIN labs_labs l ON l.id = a.lab_id \
         JOIN labs_versions v ON v.lab_id = a.lab_id AND v.number = a.version \
         LEFT JOIN grading_assignments g ON g.assignment_id = a.id \
         LEFT JOIN labs_library_versions lv \
         ON lv.library_id = l.library_id AND lv.version = l.library_version \
         WHERE a.lab_id = $1 AND a.opens_at <= $2 \
         AND (a.cohort_id = ANY($3) OR NOT EXISTS ( \
         SELECT 1 FROM labs_assignments own WHERE own.lab_id = $1 AND own.cohort_id = ANY($3))) \
         ORDER BY a.opens_at DESC LIMIT 1",
    )
    .bind(lab)
    .bind(now)
    .bind(batches)
    .fetch_optional(pool)
    .await
    .map_err(|error| ShelfError(error.to_string()))?;
    if let Some(row) = row {
        return decode_notebook(lab, &row)
            .map(Some)
            .map_err(|error| ShelfError(error.to_string()));
    }
    let trial = sqlx::query(
        "SELECT t.slug, t.title, t.runtime::text AS runtime, t.memory_mb, \
         lv.manifest -> 'dataset' ->> 'library_slug' AS dataset, \
         COALESCE(lv.manifest ->> 'objective', l.summary) AS objective, \
         ARRAY(SELECT jsonb_array_elements_text(CASE WHEN jsonb_typeof(lv.manifest -> 'steps') = 'array' THEN lv.manifest -> 'steps' ELSE '[]'::jsonb END)) AS steps \
         FROM labs_trials t \
         LEFT JOIN labs_labs l ON l.id = t.lab_id \
         LEFT JOIN labs_library_versions lv \
         ON lv.library_id = COALESCE(t.library_id, l.library_id) \
         AND lv.version = COALESCE(t.library_version, l.library_version) \
         WHERE t.id = $1 AND t.started_at > $2 - interval '1 day'",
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
            ("either", Some(memory)) => RunsOn::Either {
                memory_mib: NonZeroU32::try_from(u32::try_from(memory)?)?,
            },
            _ => RunsOn::Browser,
        },
    )
}

fn brief(row: &PgRow) -> Result<LabBrief, Box<dyn Error>> {
    Ok(LabBrief {
        objective: row.try_get("objective")?,
        steps: row.try_get("steps")?,
    })
}

fn declared(row: &PgRow) -> Result<Vec<DatasetSlug>, Box<dyn Error>> {
    Ok(row
        .try_get::<Option<String>, _>("dataset")?
        .and_then(|slug| DatasetSlug::new(slug).ok())
        .into_iter()
        .collect())
}

fn decode_trial(trial: Uuid, row: &PgRow) -> Result<LabNotebook, Box<dyn Error>> {
    let slug = row.try_get::<String, _>("slug")?;
    Ok(LabNotebook {
        code: LabCode::new(slug.to_ascii_lowercase().replace('_', "-"))?,
        title: format!("Trial: {}", row.try_get::<String, _>("title")?),
        runs_on: runs_on(row)?,
        files: BlobKey::new(format!("trials/{trial}/files"))?,
        grading_assignment: None,
        datasets: declared(row)?,
        brief: brief(row)?,
    })
}

pub async fn class_gpu(pool: &PgPool, now: OffsetDateTime) -> Result<ClassGpu, ShelfError> {
    let rows: Vec<(String, i32, bool)> = sqlx::query_as(
        "SELECT regexp_replace(s.resource, '^nvidia\\.com/', '') AS name, s.size_gb, \
           bool_or(NOT EXISTS ( \
             SELECT 1 FROM booking_bookings b \
             WHERE b.slice_id = s.id AND b.state IN ('confirmed', 'active') \
               AND b.starts_at <= $1 AND b.ends_at > $1)) AS free \
         FROM booking_slices s \
         WHERE s.pool = 'student' AND s.bookable AND s.in_service \
         GROUP BY 1, 2 ORDER BY 2, 1",
    )
    .bind(now)
    .fetch_all(pool)
    .await
    .map_err(|error| ShelfError(error.to_string()))?;
    Ok(ClassGpu {
        shares: rows
            .into_iter()
            .filter_map(|(name, size, free)| {
                Some(GpuShare {
                    name,
                    size_gb: u16::try_from(size).ok()?,
                    free,
                })
            })
            .collect(),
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
        datasets: declared(row)?,
        brief: brief(row)?,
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

pub async fn lab_plan(
    pool: &PgPool,
    lab: Uuid,
    batches: &[Uuid],
    now: OffsetDateTime,
) -> Result<Option<LabPlan>, ShelfError> {
    let unread = |error: sqlx::Error| ShelfError(error.to_string());
    let assignment = sqlx::query(
        "SELECT id, version, due_at FROM labs_assignments \
         WHERE lab_id = $1 AND cohort_id = ANY($2) AND opens_at <= $3 \
         ORDER BY opens_at DESC LIMIT 1",
    )
    .bind(lab)
    .bind(batches)
    .bind(now)
    .fetch_optional(pool)
    .await
    .map_err(unread)?;
    let Some(assignment) = assignment else {
        return Ok(None);
    };
    let version: i32 = assignment.try_get("version").map_err(unread)?;
    let rows = sqlx::query(
        "SELECT id, position, title, aim, instructions, device::text AS device \
         FROM labs_experiments WHERE lab_id = $1 AND lab_version = $2 ORDER BY position",
    )
    .bind(lab)
    .bind(version)
    .fetch_all(pool)
    .await
    .map_err(unread)?;
    if rows.is_empty() {
        return Ok(None);
    }
    let experiments = rows
        .iter()
        .map(|row| {
            Ok(PlannedSection {
                experiment: row.try_get("id")?,
                position: row.try_get("position")?,
                title: row.try_get("title")?,
                aim: row.try_get("aim")?,
                instructions: row.try_get("instructions")?,
                gpu: row.try_get::<String, _>("device")? == "gpu",
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(unread)?;
    Ok(Some(LabPlan {
        version,
        assignment: Some(assignment.try_get("id").map_err(unread)?),
        due_at: Some(assignment.try_get("due_at").map_err(unread)?),
        experiments,
    }))
}

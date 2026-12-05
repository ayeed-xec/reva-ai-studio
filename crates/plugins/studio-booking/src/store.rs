use sqlx::{PgConnection, PgExecutor};
use studio_plugin::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::booking::Booking;
use crate::domain::drift::{Drift, DriftKind};
use crate::domain::lifecycle::{BookingState, Ending, Session, Stage};
use crate::domain::names::{BookingId, Minutes, Pool, SliceId};
use crate::domain::slice::Slice;
use crate::domain::slot::TimeSlot;
use crate::error::BookingError;

const SLOT_TAKEN: &str = "23P01";
const SLOT_RACE_LOST: &str = "40P01";
const ONE_WAITING_PER_PERSON: &str = "booking_bookings_one_waiting_per_person";

struct BookingRow {
    id: Uuid,
    user_id: Uuid,
    pool: Pool,
    state: BookingState,
    slice_id: Option<String>,
    starts_at: Option<OffsetDateTime>,
    ends_at: Option<OffsetDateTime>,
    checked_in_at: Option<OffsetDateTime>,
    session_started_at: Option<OffsetDateTime>,
    session_lost_at: Option<OffsetDateTime>,
    minutes_lost: i32,
    ended_at: Option<OffsetDateTime>,
    charged_at: Option<OffsetDateTime>,
    created_at: OffsetDateTime,
}

#[derive(Clone)]
pub struct SliceRow {
    pub id: String,
    pub node: String,
    pub gpu_index: i32,
    pub mig_instance: Option<i32>,
    pub size_gb: i32,
    pub pool: Pool,
    pub purpose: String,
    pub bookable: bool,
}

impl From<&Slice> for SliceRow {
    fn from(slice: &Slice) -> Self {
        Self {
            id: slice.id.to_string(),
            node: slice.node.as_str().to_owned(),
            gpu_index: i32::from(slice.gpu_index),
            mig_instance: slice.mig_instance.map(i32::from),
            size_gb: i32::from(slice.size_gb.get()),
            pool: slice.pool,
            purpose: slice.purpose.clone(),
            bookable: slice.bookable,
        }
    }
}

pub struct DriftRow {
    pub kind: DriftKind,
    pub detail: String,
    pub slice_ids: Vec<String>,
    pub first_seen_at: OffsetDateTime,
    pub last_seen_at: OffsetDateTime,
}

pub enum Inserted {
    Booked,
    Contended,
    AlreadyWaiting,
}

struct Columns {
    state: BookingState,
    starts_at: Option<OffsetDateTime>,
    ends_at: Option<OffsetDateTime>,
    checked_in_at: Option<OffsetDateTime>,
    session_started_at: Option<OffsetDateTime>,
    session_lost_at: Option<OffsetDateTime>,
    minutes_lost: i32,
    ended_at: Option<OffsetDateTime>,
    minutes_held: Option<i32>,
}

pub async fn upsert_slice(
    executor: impl PgExecutor<'_>,
    slice: &Slice,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        r#"INSERT INTO booking_slices
               (id, node, gpu_index, mig_instance, size_gb, pool, resource, purpose, bookable,
                in_service, created_at, updated_at)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, true, $10, $10)
           ON CONFLICT (id) DO UPDATE SET
               node = excluded.node,
               gpu_index = excluded.gpu_index,
               mig_instance = excluded.mig_instance,
               size_gb = excluded.size_gb,
               pool = excluded.pool,
               resource = excluded.resource,
               purpose = excluded.purpose,
               bookable = excluded.bookable,
               in_service = true,
               updated_at = excluded.updated_at"#,
        slice.id.as_str(),
        slice.node.as_str(),
        i32::from(slice.gpu_index),
        slice.mig_instance.map(i32::from),
        i32::from(slice.size_gb.get()),
        slice.pool as Pool,
        slice.resource.as_str(),
        slice.purpose,
        slice.bookable,
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn retire_slices_except(
    executor: impl PgExecutor<'_>,
    configured: &[String],
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        "UPDATE booking_slices SET in_service = false, updated_at = $2
         WHERE in_service AND NOT (id = ANY($1))",
        configured,
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn slices_in_service(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<SliceRow>, BookingError> {
    Ok(sqlx::query_as!(
        SliceRow,
        r#"SELECT id, node, gpu_index, mig_instance, size_gb, pool AS "pool: Pool", purpose, bookable
           FROM booking_slices
           WHERE in_service
           ORDER BY id"#
    )
    .fetch_all(executor)
    .await?)
}

pub async fn bookable_sizes(executor: impl PgExecutor<'_>) -> Result<Vec<i32>, BookingError> {
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT size_gb FROM booking_slices WHERE in_service AND bookable ORDER BY size_gb",
    )
    .fetch_all(executor)
    .await?)
}

pub async fn free_slice(
    executor: impl PgExecutor<'_>,
    pool: Pool,
    slot: TimeSlot,
    at_least_gb: i32,
) -> Result<Option<SliceId>, BookingError> {
    let id = sqlx::query_scalar!(
        r#"SELECT candidate.id
           FROM booking_slices candidate
           WHERE candidate.pool = $1 AND candidate.bookable AND candidate.in_service
             AND candidate.size_gb >= $4
             AND NOT EXISTS (
                 SELECT 1 FROM booking_bookings held
                 WHERE held.slice_id = candidate.id
                   AND held.state IN ('confirmed', 'active')
                   AND held.starts_at < $3 AND held.ends_at > $2)
           ORDER BY candidate.id
           LIMIT 1"#,
        pool as Pool,
        slot.start(),
        slot.end(),
        at_least_gb,
    )
    .fetch_optional(executor)
    .await?;
    id.map(|id| SliceId::new(id).map_err(|invalid| BookingError::CorruptSlice(invalid.0)))
        .transpose()
}

pub async fn live_on_resource(
    connection: &mut PgConnection,
    slice: &Slice,
    states: &[BookingState],
    from: OffsetDateTime,
    to: OffsetDateTime,
    besides: Option<BookingId>,
) -> Result<i64, BookingError> {
    let key = format!(
        "booking-shares {} {}",
        slice.node.as_str(),
        slice.resource.as_str()
    );
    sqlx::query!("SELECT pg_advisory_xact_lock(hashtext($1))", key)
        .execute(&mut *connection)
        .await?;
    Ok(sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!"
           FROM booking_bookings held
           JOIN booking_slices s ON s.id = held.slice_id
           WHERE s.node = $1 AND s.resource = $2
             AND held.state = ANY($3)
             AND held.starts_at < $5 AND held.ends_at > $4
             AND ($6::uuid IS NULL OR held.id <> $6)"#,
        slice.node.as_str(),
        slice.resource.as_str(),
        states as &[BookingState],
        from,
        to,
        besides.map(BookingId::as_uuid),
    )
    .fetch_one(&mut *connection)
    .await?)
}

pub async fn insert_booking(
    executor: impl PgExecutor<'_>,
    booking: &Booking,
    now: OffsetDateTime,
) -> Result<Inserted, BookingError> {
    let columns = columns(booking.stage);
    let inserted = sqlx::query!(
        r#"INSERT INTO booking_bookings
               (id, user_id, pool, state, slice_id, starts_at, ends_at, checked_in_at,
                session_started_at, session_lost_at, minutes_lost, ended_at, minutes_held,
                created_at, updated_at)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $14)"#,
        booking.id.as_uuid(),
        booking.holder.as_uuid(),
        booking.pool as Pool,
        columns.state as BookingState,
        booking.slice.as_ref().map(SliceId::as_str),
        columns.starts_at,
        columns.ends_at,
        columns.checked_in_at,
        columns.session_started_at,
        columns.session_lost_at,
        columns.minutes_lost,
        columns.ended_at,
        columns.minutes_held,
        now,
    )
    .execute(executor)
    .await;
    match inserted {
        Ok(_) => Ok(Inserted::Booked),
        Err(error) => match error.as_database_error() {
            Some(database)
                if matches!(
                    database.code().as_deref(),
                    Some(SLOT_TAKEN | SLOT_RACE_LOST)
                ) =>
            {
                Ok(Inserted::Contended)
            }
            Some(database) if database.constraint() == Some(ONE_WAITING_PER_PERSON) => {
                Ok(Inserted::AlreadyWaiting)
            }
            _ => Err(error.into()),
        },
    }
}

pub async fn save_booking(
    executor: impl PgExecutor<'_>,
    booking: &Booking,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    let columns = columns(booking.stage);
    sqlx::query!(
        r#"UPDATE booking_bookings SET
               state = $2, slice_id = $3, starts_at = $4, ends_at = $5, checked_in_at = $6,
               session_started_at = $7, session_lost_at = $8, minutes_lost = $9, ended_at = $10,
               minutes_held = $11, updated_at = $12
           WHERE id = $1"#,
        booking.id.as_uuid(),
        columns.state as BookingState,
        booking.slice.as_ref().map(SliceId::as_str),
        columns.starts_at,
        columns.ends_at,
        columns.checked_in_at,
        columns.session_started_at,
        columns.session_lost_at,
        columns.minutes_lost,
        columns.ended_at,
        columns.minutes_held,
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn set_session_closed(
    executor: impl PgExecutor<'_>,
    booking: BookingId,
    closed: bool,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        "UPDATE booking_bookings SET session_closed = $2, updated_at = $3 WHERE id = $1",
        booking.as_uuid(),
        closed,
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn closed_sessions(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<BookingId>, BookingError> {
    Ok(sqlx::query_scalar!(
        "SELECT id FROM booking_bookings WHERE state = 'active' AND session_closed"
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(BookingId::from_uuid)
    .collect())
}

pub async fn mark_charged(
    executor: impl PgExecutor<'_>,
    booking: BookingId,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        "UPDATE booking_bookings SET charged_at = $2, updated_at = $2
         WHERE id = $1 AND charged_at IS NULL",
        booking.as_uuid(),
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn insert_transition(
    executor: impl PgExecutor<'_>,
    booking: BookingId,
    from: Option<BookingState>,
    to: BookingState,
    actor: Option<UserId>,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        r#"INSERT INTO booking_transitions
               (id, booking_id, from_state, to_state, actor_id, at, created_at, updated_at)
           VALUES ($1, $2, $3, $4, $5, $6, $6, $6)"#,
        Uuid::now_v7(),
        booking.as_uuid(),
        from as Option<BookingState>,
        to as BookingState,
        actor.map(UserId::as_uuid),
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn booking_for_update(
    executor: impl PgExecutor<'_>,
    id: BookingId,
) -> Result<Option<Booking>, BookingError> {
    sqlx::query_as!(
        BookingRow,
        r#"SELECT id, user_id, pool AS "pool: Pool", state AS "state: BookingState", slice_id,
                  starts_at, ends_at, checked_in_at, session_started_at, session_lost_at,
                  minutes_lost, ended_at, charged_at, created_at
           FROM booking_bookings
           WHERE id = $1
           FOR UPDATE"#,
        id.as_uuid(),
    )
    .fetch_optional(executor)
    .await?
    .map(booking)
    .transpose()
}

pub async fn bookings_by_id(
    executor: impl PgExecutor<'_>,
    ids: &[Uuid],
) -> Result<Vec<Booking>, BookingError> {
    sqlx::query_as!(
        BookingRow,
        r#"SELECT id, user_id, pool AS "pool: Pool", state AS "state: BookingState", slice_id,
                  starts_at, ends_at, checked_in_at, session_started_at, session_lost_at,
                  minutes_lost, ended_at, charged_at, created_at
           FROM booking_bookings
           WHERE id = ANY($1)"#,
        ids,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(booking)
    .collect()
}

pub async fn bookings_in_state(
    executor: impl PgExecutor<'_>,
    state: BookingState,
) -> Result<Vec<Booking>, BookingError> {
    sqlx::query_as!(
        BookingRow,
        r#"SELECT id, user_id, pool AS "pool: Pool", state AS "state: BookingState", slice_id,
                  starts_at, ends_at, checked_in_at, session_started_at, session_lost_at,
                  minutes_lost, ended_at, charged_at, created_at
           FROM booking_bookings
           WHERE state = $1
           ORDER BY created_at"#,
        state as BookingState,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(booking)
    .collect()
}

pub async fn standby_queue(
    executor: impl PgExecutor<'_>,
    pool: Pool,
) -> Result<Vec<Booking>, BookingError> {
    sqlx::query_as!(
        BookingRow,
        r#"SELECT id, user_id, pool AS "pool: Pool", state AS "state: BookingState", slice_id,
                  starts_at, ends_at, checked_in_at, session_started_at, session_lost_at,
                  minutes_lost, ended_at, charged_at, created_at
           FROM booking_bookings
           WHERE state = 'standby' AND pool = $1
           ORDER BY created_at
           FOR UPDATE"#,
        pool as Pool,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(booking)
    .collect()
}

pub async fn holder_bookings(
    executor: impl PgExecutor<'_>,
    holder: UserId,
    pool: Pool,
    since: OffsetDateTime,
) -> Result<Vec<Booking>, BookingError> {
    sqlx::query_as!(
        BookingRow,
        r#"SELECT id, user_id, pool AS "pool: Pool", state AS "state: BookingState", slice_id,
                  starts_at, ends_at, checked_in_at, session_started_at, session_lost_at,
                  minutes_lost, ended_at, charged_at, created_at
           FROM booking_bookings
           WHERE user_id = $1 AND pool = $2
             AND (state IN ('standby', 'confirmed', 'active')
                  OR (state IN ('completed', 'reclaimed') AND charged_at IS NULL)
                  OR created_at >= $3)
           ORDER BY created_at DESC
           LIMIT 50"#,
        holder.as_uuid(),
        pool as Pool,
        since,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(booking)
    .collect()
}

pub async fn bookings_overlapping(
    executor: impl PgExecutor<'_>,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<Vec<Booking>, BookingError> {
    sqlx::query_as!(
        BookingRow,
        r#"SELECT id, user_id, pool AS "pool: Pool", state AS "state: BookingState", slice_id,
                  starts_at, ends_at, checked_in_at, session_started_at, session_lost_at,
                  minutes_lost, ended_at, charged_at, created_at
           FROM booking_bookings
           WHERE starts_at < $2 AND ends_at > $1
           ORDER BY starts_at, slice_id"#,
        from,
        to,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(booking)
    .collect()
}

pub async fn ended_uncharged(executor: impl PgExecutor<'_>) -> Result<Vec<Booking>, BookingError> {
    sqlx::query_as!(
        BookingRow,
        r#"SELECT id, user_id, pool AS "pool: Pool", state AS "state: BookingState", slice_id,
                  starts_at, ends_at, checked_in_at, session_started_at, session_lost_at,
                  minutes_lost, ended_at, charged_at, created_at
           FROM booking_bookings
           WHERE state IN ('completed', 'reclaimed') AND charged_at IS NULL
           ORDER BY ended_at"#
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(booking)
    .collect()
}

pub async fn replace_drift(
    connection: &mut PgConnection,
    drift: &[Drift],
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    let keys: Vec<String> = drift.iter().map(Drift::key).collect();
    sqlx::query!("DELETE FROM booking_drift WHERE NOT (key = ANY($1))", &keys)
        .execute(&mut *connection)
        .await?;
    for (entry, key) in drift.iter().zip(&keys) {
        let slices: Vec<String> = entry.slices().iter().map(ToString::to_string).collect();
        sqlx::query!(
            r#"INSERT INTO booking_drift
                   (key, kind, detail, slice_ids, first_seen_at, last_seen_at, created_at,
                    updated_at)
               VALUES ($1, $2, $3, $4, $5, $5, $5, $5)
               ON CONFLICT (key) DO UPDATE SET
                   kind = excluded.kind,
                   detail = excluded.detail,
                   slice_ids = excluded.slice_ids,
                   last_seen_at = excluded.last_seen_at,
                   updated_at = excluded.updated_at"#,
            key,
            entry.kind() as DriftKind,
            entry.describe(),
            &slices,
            now,
        )
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

pub async fn drift(executor: impl PgExecutor<'_>) -> Result<Vec<DriftRow>, BookingError> {
    Ok(sqlx::query_as!(
        DriftRow,
        r#"SELECT kind AS "kind: DriftKind", detail, slice_ids, first_seen_at, last_seen_at
           FROM booking_drift
           ORDER BY first_seen_at, key"#
    )
    .fetch_all(executor)
    .await?)
}

pub async fn record_reconciliation(
    executor: impl PgExecutor<'_>,
    drift_count: usize,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        "INSERT INTO booking_reconciliations (id, ran_at, drift_count, created_at, updated_at)
         VALUES ($1, $2, $3, $2, $2)",
        Uuid::now_v7(),
        now,
        i32::try_from(drift_count).unwrap_or(i32::MAX),
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn last_reconciliation(
    executor: impl PgExecutor<'_>,
) -> Result<Option<OffsetDateTime>, BookingError> {
    Ok(
        sqlx::query_scalar!("SELECT max(ran_at) FROM booking_reconciliations")
            .fetch_one(executor)
            .await?,
    )
}

fn columns(stage: Stage) -> Columns {
    let slot = stage.slot();
    let milestones = stage.milestones();
    Columns {
        state: stage.state(),
        starts_at: slot.map(TimeSlot::start),
        ends_at: slot.map(TimeSlot::end),
        checked_in_at: milestones.checked_in_at,
        session_started_at: milestones.session_started_at,
        session_lost_at: milestones.session_lost_at,
        minutes_lost: minutes(milestones.minutes_lost),
        ended_at: milestones.ended_at,
        minutes_held: stage.ending().map(|ending| minutes(ending.held())),
    }
}

fn minutes(value: Minutes) -> i32 {
    i32::try_from(value.get()).unwrap_or(i32::MAX)
}

fn booking(row: BookingRow) -> Result<Booking, BookingError> {
    let id = BookingId::from_uuid(row.id);
    let corrupt = |detail| BookingError::Corrupt {
        booking: id,
        detail,
    };
    let slot = match (row.starts_at, row.ends_at) {
        (Some(start), Some(end)) => {
            Some(TimeSlot::new(start, end).map_err(|_| corrupt("a slot that ends as it starts"))?)
        }
        (None, None) => None,
        _ => return Err(corrupt("only one end of its slot")),
    };
    let held = || slot.ok_or_else(|| corrupt("no slot"));
    let checked_in = || row.checked_in_at.ok_or_else(|| corrupt("no check-in time"));
    let minutes_lost = Minutes::new(
        u32::try_from(row.minutes_lost).map_err(|_| corrupt("negative lost minutes"))?,
    );
    let ending = || -> Result<Ending, BookingError> {
        Ok(Ending {
            checked_in_at: checked_in()?,
            started_at: row.session_started_at,
            ended_at: row.ended_at.ok_or_else(|| corrupt("no end time"))?,
            minutes_lost,
        })
    };
    let stage = match row.state {
        BookingState::Standby => Stage::Standby,
        BookingState::Confirmed => Stage::Confirmed(held()?),
        BookingState::Active => Stage::Active(
            held()?,
            Session {
                checked_in_at: checked_in()?,
                started_at: row.session_started_at,
                lost_at: row.session_lost_at,
                minutes_lost,
            },
        ),
        BookingState::Completed => Stage::Completed(held()?, ending()?),
        BookingState::Released => Stage::Released(held()?),
        BookingState::Cancelled => Stage::Cancelled(slot),
        BookingState::Reclaimed => Stage::Reclaimed(held()?, ending()?),
    };
    Ok(Booking {
        id,
        holder: UserId::from_uuid(row.user_id),
        pool: row.pool,
        slice: row
            .slice_id
            .map(SliceId::new)
            .transpose()
            .map_err(|_| corrupt("an invalid slice id"))?,
        stage,
        charged: row.charged_at.is_some(),
        created_at: row.created_at,
    })
}

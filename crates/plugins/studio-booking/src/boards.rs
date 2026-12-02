use std::collections::HashMap;

use sqlx::PgPool;
use studio_plugin::UserId;
use time::{Duration, OffsetDateTime, Time};
use uuid::Uuid;

use crate::desk::Desk;
use crate::domain::booking::Booking;
use crate::domain::lifecycle::BookingState;
use crate::domain::names::{Minutes, Pool};
use crate::domain::slot::Day;
use crate::error::BookingError;
use crate::service;
use crate::store::{self, DriftRow, SliceRow};

const HISTORY: Duration = Duration::days(7);

pub struct HolderOverview {
    pub days: Vec<Day>,
    pub slices: Vec<SliceRow>,
    pub pool_bookings: Vec<Booking>,
    pub mine: Vec<Booking>,
    pub available: Minutes,
}

pub struct AllocationOverview {
    pub slices: Vec<SliceRow>,
    pub today: Vec<Booking>,
    pub standby: Vec<Booking>,
    pub drift: Vec<DriftRow>,
    pub last_reconciled_at: Option<OffsetDateTime>,
    pub names: HashMap<Uuid, String>,
}

pub async fn holder_overview(
    desk: &Desk,
    db: &PgPool,
    holder: UserId,
    pool: Pool,
    now: OffsetDateTime,
) -> Result<HolderOverview, BookingError> {
    let days = desk.settings.grid(pool).days(now);
    let until = days
        .iter()
        .flat_map(|day| &day.slots)
        .map(|slot| slot.end())
        .max()
        .unwrap_or(now);
    let slices = store::slices_in_service(db)
        .await?
        .into_iter()
        .filter(|slice| slice.pool == pool)
        .collect();
    let pool_bookings = store::bookings_overlapping(db, local_midnight(desk, now), until)
        .await?
        .into_iter()
        .filter(|booking| booking.pool == pool)
        .collect();
    let mut connection = db.acquire().await?;
    let available = service::available(desk, &mut connection, holder, pool, now).await?;
    let mine = store::holder_bookings(&mut *connection, holder, pool, now - HISTORY).await?;
    Ok(HolderOverview {
        days,
        slices,
        pool_bookings,
        mine,
        available,
    })
}

pub async fn allocation(
    desk: &Desk,
    db: &PgPool,
    now: OffsetDateTime,
) -> Result<AllocationOverview, BookingError> {
    let midnight = local_midnight(desk, now);
    let names = studio_auth::service::users(db)
        .await?
        .into_iter()
        .map(|user| (user.id.as_uuid(), user.display_name))
        .collect();
    Ok(AllocationOverview {
        slices: store::slices_in_service(db).await?,
        today: store::bookings_overlapping(db, midnight, midnight + Duration::DAY).await?,
        standby: store::bookings_in_state(db, BookingState::Standby).await?,
        drift: store::drift(db).await?,
        last_reconciled_at: store::last_reconciliation(db).await?,
        names,
    })
}

fn local_midnight(desk: &Desk, now: OffsetDateTime) -> OffsetDateTime {
    now.to_offset(desk.settings.offset())
        .replace_time(Time::MIDNIGHT)
}

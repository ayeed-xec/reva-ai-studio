use std::collections::{HashMap, HashSet};

use sqlx::PgPool;
use studio_compute::node::UnreadNamespace;
use studio_plugin::UserId;
use time::{Duration, OffsetDateTime, Time};
use uuid::Uuid;

use crate::desk::Desk;
use crate::domain::booking::Booking;
use crate::domain::lending::{Loan, Switches, lender_for, size_needed};
use crate::domain::lifecycle::BookingState;
use crate::domain::names::{BookingId, Minutes, Pool};
use crate::domain::slot::Day;
use crate::error::BookingError;
use crate::lending;
use crate::service;
use crate::store::{self, DriftRow, SliceRow};

const HISTORY: Duration = Duration::days(7);

pub struct HolderOverview {
    pub days: Vec<Day>,
    pub slices: Vec<SliceRow>,
    pub pool_bookings: Vec<Booking>,
    pub lendable: Vec<SliceRow>,
    pub lender_bookings: Vec<Booking>,
    pub mine: Vec<Booking>,
    pub loans: HashMap<BookingId, Loan>,
    pub available: Minutes,
}

pub struct AllocationOverview {
    pub slices: Vec<SliceRow>,
    pub today: Vec<Booking>,
    pub standby: Vec<Booking>,
    pub drift: Vec<DriftRow>,
    pub last_reconciled_at: Option<OffsetDateTime>,
    pub unread: Vec<UnreadNamespace>,
    pub switches: Switches,
    pub loans: Vec<Loan>,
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
    crate::reconcile::seed_slices(desk, db, now).await?;
    let all_slices = store::slices_in_service(db).await?;
    let switches = lending::switches(db).await?;
    let needed = size_needed(&desk.settings.slices, pool).map_or(0, |size| i32::from(size.get()));
    let lendable: Vec<SliceRow> = lender_for(pool, switches)
        .map(|lender| {
            all_slices
                .iter()
                .filter(|slice| slice.pool == lender && slice.bookable && slice.size_gb >= needed)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let slices: Vec<SliceRow> = all_slices
        .into_iter()
        .filter(|slice| slice.pool == pool)
        .collect();
    let overlapping = store::bookings_overlapping(db, local_midnight(desk, now), until).await?;
    let on = |rows: &[SliceRow]| -> Vec<Booking> {
        let ids: HashSet<&str> = rows.iter().map(|slice| slice.id.as_str()).collect();
        overlapping
            .iter()
            .filter(|booking| {
                booking
                    .slice
                    .as_ref()
                    .is_some_and(|slice| ids.contains(slice.as_str()))
            })
            .cloned()
            .collect()
    };
    let pool_bookings = on(&slices);
    let lender_bookings = on(&lendable);
    let mut connection = db.acquire().await?;
    let available = service::available(desk, &mut connection, holder, pool, now).await?;
    let mine = store::holder_bookings(&mut *connection, holder, pool, now - HISTORY).await?;
    let ids: Vec<_> = mine
        .iter()
        .chain(&pool_bookings)
        .map(|booking| booking.id.as_uuid())
        .collect();
    let loans = lending::store::loans_for(&mut *connection, &ids)
        .await?
        .into_iter()
        .map(|loan| (loan.booking, loan))
        .collect();
    Ok(HolderOverview {
        days,
        slices,
        pool_bookings,
        lendable,
        lender_bookings,
        mine,
        loans,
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
    let today = store::bookings_overlapping(db, midnight, midnight + Duration::DAY).await?;
    Ok(AllocationOverview {
        slices: desk.settings.slices.iter().map(SliceRow::from).collect(),
        today,
        standby: store::bookings_in_state(db, BookingState::Standby).await?,
        drift: store::drift(db).await?,
        last_reconciled_at: store::last_reconciliation(db).await?,
        unread: desk.last_check.unread(),
        switches: lending::switches(db).await?,
        loans: lending::loans(db, now).await?,
        names,
    })
}

fn local_midnight(desk: &Desk, now: OffsetDateTime) -> OffsetDateTime {
    now.to_offset(desk.settings.offset())
        .replace_time(Time::MIDNIGHT)
}

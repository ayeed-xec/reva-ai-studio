use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::events::NotificationRequested;
use studio_plugin::{Caller, PluginState, Problem, UserId};
use time::OffsetDateTime;

use sqlx::PgPool;
use uuid::Uuid;

use super::views::BookingView;
use crate::aidaptiv::{self, AidaptivOffer, AidaptivRow, BookingKind};
use crate::boards::{self, HolderOverview};
use crate::desk::Desk;
use crate::domain::booking::Booking;
use crate::domain::lending::{Loan, notice_fits_before};
use crate::domain::lifecycle::Stage;
use crate::domain::names::{BookingId, Minutes, Pool, SliceId};
use crate::domain::slot::TimeSlot;
use crate::error::BookingError;
use crate::service::{self, HolderAction};
use crate::store::SliceRow;
use crate::{lending, reconcile};

#[derive(Serialize)]
pub struct HolderBoard {
    #[serde(with = "time::serde::rfc3339")]
    read_at: OffsetDateTime,
    pool: Pool,
    slot_minutes: Minutes,
    available_minutes: Minutes,
    borrow_from: Option<Pool>,
    days: Vec<DayView>,
    slices: Vec<SliceNow>,
    bookings: Vec<BookingView>,
    aidaptiv: Option<AidaptivOffer>,
}

#[derive(Serialize)]
struct DayView {
    date: String,
    slots: Vec<SlotView>,
}

#[derive(Serialize)]
struct SlotView {
    #[serde(with = "time::serde::rfc3339")]
    starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    ends_at: OffsetDateTime,
    status: SlotStatus,
    free: usize,
    borrowable: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum SlotStatus {
    Past,
    InProgress,
    Free,
    Full,
    Yours,
}

#[derive(Serialize)]
struct SliceNow {
    id: String,
    size_gb: i32,
    purpose: String,
    status: SliceStatus,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum SliceStatus {
    Free,
    Booked,
    InUse,
    NotBookable,
}

#[derive(Deserialize)]
pub struct BookRequest {
    #[serde(with = "time::serde::rfc3339")]
    starts_at: OffsetDateTime,
    #[serde(default)]
    kind: BookingKind,
}

#[derive(Clone)]
pub struct Counter {
    pub desk: Arc<Desk>,
    pub pool: Pool,
}

pub async fn board(
    State(state): State<PluginState>,
    Extension(Counter { desk, pool }): Extension<Counter>,
    caller: Caller,
) -> Result<Json<HolderBoard>, Problem> {
    let now = state.clock.now();
    let overview =
        boards::holder_overview(&desk, state.db.pool(), caller.user(), pool, now).await?;
    Ok(Json(HolderBoard {
        read_at: now,
        pool,
        slot_minutes: desk.settings.grid(pool).slot_minutes(),
        available_minutes: overview.available,
        borrow_from: overview.lendable.first().map(|slice| slice.pool),
        days: days(&overview, caller.user(), now),
        slices: overview
            .slices
            .iter()
            .map(|slice| slice_now(slice, &overview.pool_bookings, now))
            .collect(),
        bookings: views(&desk, state.db.pool(), &overview.mine, &overview.loans).await?,
        aidaptiv: aidaptiv::offer(&desk, &state.policy(), caller.user(), pool).await,
    }))
}

async fn views(
    desk: &Desk,
    db: &PgPool,
    bookings: &[Booking],
    loans: &HashMap<BookingId, Loan>,
) -> Result<Vec<BookingView>, BookingError> {
    let ids: Vec<Uuid> = bookings
        .iter()
        .map(|booking| booking.id.as_uuid())
        .collect();
    let rows: HashMap<BookingId, AidaptivRow> = aidaptiv::store::rows(db, &ids)
        .await?
        .into_iter()
        .map(|row| (row.booking, row))
        .collect();
    Ok(bookings
        .iter()
        .map(|booking| view(desk, booking, loans.get(&booking.id), rows.get(&booking.id)))
        .collect())
}

fn view(
    desk: &Desk,
    booking: &Booking,
    loan: Option<&Loan>,
    row: Option<&AidaptivRow>,
) -> BookingView {
    BookingView::from(booking).lent_by(loan).fine_tuning(
        row,
        row.and_then(|row| aidaptiv::connect_command(desk, row)),
    )
}

async fn one_view(
    desk: &Desk,
    db: &PgPool,
    booking: &Booking,
) -> Result<BookingView, BookingError> {
    let loan = lending::loan_of(db, booking.id).await?;
    let row = aidaptiv::store::row(db, booking.id).await?;
    Ok(view(desk, booking, loan.as_ref(), row.as_ref()))
}

pub async fn book(
    State(state): State<PluginState>,
    Extension(Counter { desk, pool }): Extension<Counter>,
    caller: Caller,
    Json(request): Json<BookRequest>,
) -> Result<(StatusCode, Json<BookingView>), Problem> {
    let account = match request.kind {
        BookingKind::Gpu => None,
        BookingKind::Aidaptiv => {
            Some(aidaptiv::account_for_booking(&desk, &state.policy(), caller.user(), pool).await?)
        }
    };
    reconcile::seed_slices(&desk, state.db.pool(), state.clock.now()).await?;
    let booking = service::book_as(
        &desk,
        state.db.pool(),
        caller.user(),
        pool,
        request.starts_at,
        state.clock.now(),
        account.as_ref(),
    )
    .await?;
    tell_holder(&state, &booking);
    Ok((
        StatusCode::CREATED,
        Json(one_view(&desk, state.db.pool(), &booking).await?),
    ))
}

const BOOKED_TOPIC: &str = "booking.confirmed";

fn tell_holder(state: &PluginState, booking: &Booking) {
    let Stage::Confirmed(slot) = booking.stage else {
        return;
    };
    state.publish(&NotificationRequested {
        recipient: booking.holder,
        topic: BOOKED_TOPIC,
        reference: booking.id.as_uuid().to_string(),
        facts: BTreeMap::from([
            (
                "share",
                booking
                    .slice
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_default(),
            ),
            ("starts", india_time(slot.start())),
            ("ends", india_time(slot.end())),
        ]),
    });
}

fn india_time(at: OffsetDateTime) -> String {
    let india = time::UtcOffset::from_hms(5, 30, 0).unwrap_or(time::UtcOffset::UTC);
    let local = at.to_offset(india);
    format!(
        "{} {} {}, {:02}:{:02} IST",
        local.day(),
        &local.month().to_string()[..3],
        local.year(),
        local.hour(),
        local.minute()
    )
}

pub async fn join_standby(
    State(state): State<PluginState>,
    Extension(Counter { desk, pool }): Extension<Counter>,
    caller: Caller,
) -> Result<(StatusCode, Json<BookingView>), Problem> {
    let booking = service::join_standby(
        &desk,
        state.db.pool(),
        caller.user(),
        pool,
        state.clock.now(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(BookingView::from(&booking))))
}

pub async fn act(
    State(state): State<PluginState>,
    Extension(Counter { desk, pool }): Extension<Counter>,
    caller: Caller,
    Path((id, action)): Path<(BookingId, HolderAction)>,
) -> Result<Json<BookingView>, Problem> {
    let booking = service::act(
        &desk,
        state.db.pool(),
        caller.user(),
        pool,
        id,
        action,
        state.clock.now(),
    )
    .await?;
    Ok(Json(one_view(&desk, state.db.pool(), &booking).await?))
}

struct Calendar<'a> {
    overview: &'a HolderOverview,
    bookable: usize,
    holder: UserId,
    now: OffsetDateTime,
}

fn days(overview: &HolderOverview, holder: UserId, now: OffsetDateTime) -> Vec<DayView> {
    let calendar = Calendar {
        overview,
        bookable: overview
            .slices
            .iter()
            .filter(|slice| slice.bookable)
            .count(),
        holder,
        now,
    };
    overview
        .days
        .iter()
        .map(|day| DayView {
            date: day.date.to_string(),
            slots: day
                .slots
                .iter()
                .map(|&slot| calendar.slot_view(slot))
                .collect(),
        })
        .collect()
}

impl Calendar<'_> {
    fn slot_view(&self, slot: TimeSlot) -> SlotView {
        let overview = self.overview;
        let recallable = notice_fits_before(slot.start(), self.now);
        let taken = taken_slices(&overview.pool_bookings, &overview.loans, slot, recallable);
        let free = self.bookable.saturating_sub(taken.len());
        let lent_out = taken_slices(&overview.lender_bookings, &overview.loans, slot, false);
        let borrowable = free == 0 && overview.lendable.len() > lent_out.len();
        let mine = overview
            .mine
            .iter()
            .chain(&overview.pool_bookings)
            .any(|booking| {
                booking.holder == self.holder
                    && holds(booking).is_some_and(|held| held.overlaps(slot))
            });
        let status = if slot.end() <= self.now {
            SlotStatus::Past
        } else if mine {
            SlotStatus::Yours
        } else if slot.start() <= self.now {
            SlotStatus::InProgress
        } else if free == 0 {
            SlotStatus::Full
        } else {
            SlotStatus::Free
        };
        SlotView {
            starts_at: slot.start(),
            ends_at: slot.end(),
            status,
            free,
            borrowable,
        }
    }
}

fn taken_slices<'a>(
    bookings: &'a [Booking],
    loans: &HashMap<BookingId, Loan>,
    slot: TimeSlot,
    skipping_loans: bool,
) -> BTreeSet<&'a SliceId> {
    bookings
        .iter()
        .filter(|booking| holds(booking).is_some_and(|held| held.overlaps(slot)))
        .filter(|booking| !(skipping_loans && is_open_loan(loans, booking)))
        .filter_map(|booking| booking.slice.as_ref())
        .collect()
}

fn is_open_loan(loans: &HashMap<BookingId, Loan>, booking: &Booking) -> bool {
    loans
        .get(&booking.id)
        .is_some_and(|loan| loan.stage.ended_at().is_none())
}

fn slice_now(slice: &SliceRow, bookings: &[Booking], now: OffsetDateTime) -> SliceNow {
    let current = bookings.iter().find(|booking| {
        booking.slice.as_ref().map(SliceId::as_str) == Some(slice.id.as_str())
            && holds(booking).is_some_and(|held| held.start() <= now && now < held.end())
    });
    let status = match current.map(|booking| booking.stage) {
        _ if !slice.bookable => SliceStatus::NotBookable,
        Some(Stage::Active(..)) => SliceStatus::InUse,
        Some(_) => SliceStatus::Booked,
        None => SliceStatus::Free,
    };
    SliceNow {
        id: slice.id.clone(),
        size_gb: slice.size_gb,
        purpose: slice.purpose.clone(),
        status,
    }
}

fn holds(booking: &Booking) -> Option<TimeSlot> {
    match booking.stage {
        Stage::Confirmed(slot) | Stage::Active(slot, _) => Some(slot),
        _ => None,
    }
}

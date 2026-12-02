use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem, UserId};
use time::OffsetDateTime;

use super::views::BookingView;
use crate::boards::{self, HolderOverview};
use crate::desk::Desk;
use crate::domain::booking::Booking;
use crate::domain::lifecycle::Stage;
use crate::domain::names::{BookingId, Minutes, Pool, SliceId};
use crate::domain::slot::TimeSlot;
use crate::service::{self, HolderAction};
use crate::store::SliceRow;

#[derive(Serialize)]
pub struct HolderBoard {
    #[serde(with = "time::serde::rfc3339")]
    read_at: OffsetDateTime,
    pool: Pool,
    slot_minutes: Minutes,
    available_minutes: Minutes,
    days: Vec<DayView>,
    slices: Vec<SliceNow>,
    bookings: Vec<BookingView>,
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
        days: days(&overview, caller.user(), now),
        slices: overview
            .slices
            .iter()
            .map(|slice| slice_now(slice, &overview.pool_bookings, now))
            .collect(),
        bookings: overview.mine.iter().map(BookingView::from).collect(),
    }))
}

pub async fn book(
    State(state): State<PluginState>,
    Extension(Counter { desk, pool }): Extension<Counter>,
    caller: Caller,
    Json(request): Json<BookRequest>,
) -> Result<(StatusCode, Json<BookingView>), Problem> {
    let booking = service::book(
        &desk,
        state.db.pool(),
        caller.user(),
        pool,
        request.starts_at,
        state.clock.now(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(BookingView::from(&booking))))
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
    Ok(Json(BookingView::from(&booking)))
}

fn days(overview: &HolderOverview, holder: UserId, now: OffsetDateTime) -> Vec<DayView> {
    let bookable = overview
        .slices
        .iter()
        .filter(|slice| slice.bookable)
        .count();
    overview
        .days
        .iter()
        .map(|day| DayView {
            date: day.date.to_string(),
            slots: day
                .slots
                .iter()
                .map(|&slot| slot_view(slot, &overview.pool_bookings, bookable, holder, now))
                .collect(),
        })
        .collect()
}

fn slot_view(
    slot: TimeSlot,
    bookings: &[Booking],
    bookable: usize,
    holder: UserId,
    now: OffsetDateTime,
) -> SlotView {
    let live: Vec<&Booking> = bookings
        .iter()
        .filter(|booking| holds(booking).is_some_and(|held| held.overlaps(slot)))
        .collect();
    let taken: BTreeSet<&SliceId> = live
        .iter()
        .filter_map(|booking| booking.slice.as_ref())
        .collect();
    let free = bookable.saturating_sub(taken.len());
    let status = if slot.end() <= now {
        SlotStatus::Past
    } else if live.iter().any(|booking| booking.holder == holder) {
        SlotStatus::Yours
    } else if slot.start() <= now {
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
    }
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

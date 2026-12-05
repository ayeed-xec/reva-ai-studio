use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem};
use time::OffsetDateTime;
use uuid::Uuid;

use super::views::BookingView;
use super::views::LoanView;
use crate::boards;
use crate::desk::Desk;
use crate::domain::booking::Booking;
use crate::domain::drift::DriftKind;
use crate::domain::lending::{Loan, Switches};
use crate::domain::lifecycle::Stage;
use crate::domain::names::{BookingId, Pool, SliceId};
use crate::error::BookingError;
use crate::jobs::{self, ApplyTimeRules, Reconcile};
use crate::lending;
use crate::service;
use crate::store::{DriftRow, SliceRow};

#[derive(Serialize)]
pub struct Allocation {
    #[serde(with = "time::serde::rfc3339")]
    read_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    last_reconciled_at: Option<OffsetDateTime>,
    unread_namespaces: Vec<UnreadView>,
    slices: Vec<AllocatedSlice>,
    bookings: Vec<HeldBooking>,
    standby: Vec<HeldBooking>,
    drift: Vec<DriftView>,
    lending: LendingView,
    loans: Vec<LoanView>,
}

#[derive(Serialize)]
struct UnreadView {
    namespace: String,
    reason: String,
}

#[derive(Serialize)]
pub struct LendingView {
    student_lends: bool,
    researcher_lends: bool,
}

#[derive(Deserialize)]
pub struct LendingChoice {
    enabled: bool,
}

#[derive(Serialize)]
struct AllocatedSlice {
    id: String,
    node: String,
    gpu_index: i32,
    mig_instance: Option<i32>,
    size_gb: i32,
    pool: Pool,
    purpose: String,
    bookable: bool,
    checked: bool,
    drift: bool,
    holding: Option<HeldBooking>,
}

#[derive(Serialize)]
pub struct HeldBooking {
    holder_name: String,
    #[serde(flatten)]
    booking: BookingView,
}

#[derive(Serialize)]
struct DriftView {
    kind: DriftKind,
    detail: String,
    slice_ids: Vec<String>,
    #[serde(with = "time::serde::rfc3339")]
    first_seen_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    last_seen_at: OffsetDateTime,
}

#[derive(Serialize)]
pub struct Queued {
    message: &'static str,
}

pub async fn allocation(
    State(state): State<PluginState>,
    Extension(desk): Extension<Arc<Desk>>,
) -> Result<Json<Allocation>, Problem> {
    let now = state.clock.now();
    let overview = boards::allocation(&desk, state.db.pool(), now).await?;
    let loans: HashMap<BookingId, &Loan> = overview
        .loans
        .iter()
        .map(|loan| (loan.booking, loan))
        .collect();
    let held = |booking: &Booking| held(booking, &overview.names, &loans);
    Ok(Json(Allocation {
        read_at: now,
        last_reconciled_at: overview.last_reconciled_at,
        unread_namespaces: overview
            .unread
            .iter()
            .map(|entry| UnreadView {
                namespace: entry.namespace.to_string(),
                reason: entry.reason.clone(),
            })
            .collect(),
        slices: overview
            .slices
            .iter()
            .map(|slice| AllocatedSlice {
                id: slice.id.clone(),
                node: slice.node.clone(),
                gpu_index: slice.gpu_index,
                mig_instance: slice.mig_instance,
                size_gb: slice.size_gb,
                pool: slice.pool,
                purpose: slice.purpose.clone(),
                bookable: slice.bookable,
                checked: overview.last_reconciled_at.is_some(),
                drift: overview.drift.iter().any(|entry| names_slice(entry, slice)),
                holding: holding_now(slice, &overview.today, now).map(held),
            })
            .collect(),
        bookings: overview.today.iter().map(held).collect(),
        standby: overview.standby.iter().map(held).collect(),
        drift: overview.drift.into_iter().map(DriftView::from).collect(),
        lending: lending_view(overview.switches),
        loans: overview
            .loans
            .iter()
            .map(|loan| LoanView::new(loan, &overview.names))
            .collect(),
    }))
}

pub async fn release(
    State(state): State<PluginState>,
    Extension(desk): Extension<Arc<Desk>>,
    caller: Caller,
    Path(id): Path<BookingId>,
) -> Result<Json<BookingView>, Problem> {
    let booking =
        service::stop_for_admin(&desk, state.db.pool(), caller.user(), id, state.clock.now())
            .await?;
    Ok(Json(BookingView::from(&booking)))
}

pub async fn set_lending(
    State(state): State<PluginState>,
    caller: Caller,
    Path(lender): Path<Pool>,
    Json(choice): Json<LendingChoice>,
) -> Result<Json<LendingView>, Problem> {
    let switches = lending::set_switch(
        state.db.pool(),
        caller.user(),
        lender,
        choice.enabled,
        state.clock.now(),
    )
    .await?;
    Ok(Json(lending_view(switches)))
}

pub async fn queue_time_rules(
    State(state): State<PluginState>,
) -> Result<(StatusCode, Json<Queued>), Problem> {
    let key = jobs::minute_key(state.clock.now()).map_err(BookingError::from)?;
    state
        .jobs
        .enqueue(&ApplyTimeRules {}, &key)
        .await
        .map_err(BookingError::from)?;
    Ok((
        StatusCode::ACCEPTED,
        Json(Queued {
            message: "No-shows, idle sessions and finished slots are being processed now. The board shows the result when you refresh it.",
        }),
    ))
}

pub async fn queue_reconcile(
    State(state): State<PluginState>,
) -> Result<(StatusCode, Json<Queued>), Problem> {
    let key = jobs::minute_key(state.clock.now()).map_err(BookingError::from)?;
    state
        .jobs
        .enqueue(&Reconcile {}, &key)
        .await
        .map_err(BookingError::from)?;
    Ok((
        StatusCode::ACCEPTED,
        Json(Queued {
            message: "The slices are being compared with the cluster now. The drift report updates when you refresh the board.",
        }),
    ))
}

fn lending_view(switches: Switches) -> LendingView {
    LendingView {
        student_lends: switches.lends(Pool::Student),
        researcher_lends: switches.lends(Pool::Researcher),
    }
}

fn held(
    booking: &Booking,
    names: &HashMap<Uuid, String>,
    loans: &HashMap<BookingId, &Loan>,
) -> HeldBooking {
    let holder = booking.holder.as_uuid();
    HeldBooking {
        holder_name: names
            .get(&holder)
            .cloned()
            .unwrap_or_else(|| holder.to_string()),
        booking: BookingView::from(booking).lent_by(loans.get(&booking.id).copied()),
    }
}

fn holding_now<'a>(
    slice: &SliceRow,
    today: &'a [Booking],
    now: OffsetDateTime,
) -> Option<&'a Booking> {
    today.iter().find(|booking| {
        booking.slice.as_ref().map(SliceId::as_str) == Some(slice.id.as_str())
            && match booking.stage {
                Stage::Confirmed(slot) | Stage::Active(slot, _) => {
                    slot.start() <= now && now < slot.end()
                }
                _ => false,
            }
    })
}

fn names_slice(entry: &DriftRow, slice: &SliceRow) -> bool {
    entry.slice_ids.contains(&slice.id)
}

impl From<DriftRow> for DriftView {
    fn from(row: DriftRow) -> Self {
        Self {
            kind: row.kind,
            detail: row.detail,
            slice_ids: row.slice_ids,
            first_seen_at: row.first_seen_at,
            last_seen_at: row.last_seen_at,
        }
    }
}

#[derive(Serialize)]
pub struct BookableSizes {
    sizes_gb: Vec<i32>,
}

pub async fn sizes(State(state): State<PluginState>) -> Result<Json<BookableSizes>, Problem> {
    Ok(Json(BookableSizes {
        sizes_gb: crate::store::bookable_sizes(state.db.pool()).await?,
    }))
}

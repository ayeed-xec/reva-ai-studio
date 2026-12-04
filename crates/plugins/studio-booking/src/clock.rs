use std::collections::{BTreeMap, BTreeSet};

use sqlx::PgPool;
use studio_compute::names::WorkloadName;
use studio_ports::metrics::{GpuMetric, MetricsError, RangeQuery};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::aidaptiv;
use crate::deadline::answer;
use crate::desk::Desk;
use crate::domain::booking::Booking;
use crate::domain::drift::booked;
use crate::domain::idle::{LOOK_BACK, idle_for};
use crate::domain::lifecycle::{BookingState, Event, IDLE_LIMIT, Session, Stage};
use crate::domain::names::BookingId;
use crate::error::BookingError;
use crate::service;
use crate::sessions;
use crate::settle;
use crate::store;

const SAMPLE_STEP: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClockRun {
    pub released: usize,
    pub completed: usize,
    pub reclaimed: usize,
    pub sessions_started: usize,
    pub sessions_stopped: usize,
    pub charged: usize,
}

pub async fn apply_time_rules(
    desk: &Desk,
    db: &PgPool,
    now: OffsetDateTime,
) -> Result<ClockRun, BookingError> {
    let mut run = ClockRun::default();
    for booking in store::bookings_in_state(db, BookingState::Confirmed).await? {
        if service::apply_if_due(desk, db, booking.id, Event::CheckInMissed, now)
            .await?
            .is_some()
        {
            run.released += 1;
        }
    }
    let active = store::bookings_in_state(db, BookingState::Active).await?;
    let ids: Vec<Uuid> = active.iter().map(|booking| booking.id.as_uuid()).collect();
    let fine_tuning: BTreeSet<BookingId> = aidaptiv::store::rows(db, &ids)
        .await?
        .into_iter()
        .map(|row| row.booking)
        .collect();
    for booking in active {
        let Some(event) = due(desk, &booking, fine_tuning.contains(&booking.id), now).await else {
            continue;
        };
        match service::apply_if_due(desk, db, booking.id, event, now)
            .await?
            .map(|moved| moved.stage.state())
        {
            Some(BookingState::Completed) => run.completed += 1,
            Some(BookingState::Reclaimed) => run.reclaimed += 1,
            _ => {}
        }
    }
    converge_sessions(desk, db, now, &mut run).await?;
    for booking in store::ended_uncharged(db).await? {
        if settle::charge(desk, db, booking, now).await.charged {
            run.charged += 1;
        }
    }
    Ok(run)
}

async fn due(
    desk: &Desk,
    booking: &Booking,
    fine_tuning: bool,
    now: OffsetDateTime,
) -> Option<Event> {
    let Stage::Active(slot, session) = booking.stage else {
        return None;
    };
    if now >= slot.end() {
        return Some(Event::SlotEnded);
    }
    if fine_tuning {
        return None;
    }
    let idle = idleness(desk, booking, session.started_at?, now).await;
    (idle >= IDLE_LIMIT).then_some(Event::Reclaim { idle_for: idle })
}

async fn idleness(
    desk: &Desk,
    booking: &Booking,
    started: OffsetDateTime,
    now: OffsetDateTime,
) -> Duration {
    let Some(slice) = booking.slice.as_ref().and_then(|id| desk.slice(id)) else {
        return Duration::ZERO;
    };
    let Ok(window) = RangeQuery::new(now - LOOK_BACK, now, SAMPLE_STEP) else {
        return Duration::ZERO;
    };
    let reading = answer(
        desk.metrics
            .gpu_range(GpuMetric::Utilisation, &slice.device(), &window),
        MetricsError::Unavailable,
    )
    .await;
    match reading {
        Ok(points) => idle_for(&points, started, now),
        Err(error) => {
            tracing::warn!(booking = %booking.id, %error, "GPU use could not be read; the session is not reclaimed this minute");
            Duration::ZERO
        }
    }
}

async fn converge_sessions(
    desk: &Desk,
    db: &PgPool,
    now: OffsetDateTime,
    run: &mut ClockRun,
) -> Result<(), BookingError> {
    run.sessions_stopped += aidaptiv::converge(desk, db, now).await?;
    let workloads = match sessions::running(
        desk.compute.as_ref(),
        &desk.settings.sessions.namespace,
    )
    .await
    {
        Ok(workloads) => workloads,
        Err(error) => {
            tracing::warn!(%error, "booked sessions could not be listed; they are checked again next minute");
            return Ok(());
        }
    };
    let mut running: BTreeMap<BookingId, Vec<&WorkloadName>> = BTreeMap::new();
    for workload in &workloads {
        if let Some(booking) = booked(workload) {
            running
                .entry(booking)
                .or_default()
                .push(&workload.spec.name);
        }
    }
    let ids: Vec<Uuid> = running.keys().map(|id| id.as_uuid()).collect();
    for ended in store::bookings_by_id(db, &ids)
        .await?
        .into_iter()
        .filter(|booking| booking.stage.state().is_ended())
    {
        let mut stopped = true;
        for name in running.get(&ended.id).into_iter().flatten() {
            if let Err(error) =
                sessions::stop_named(desk.compute.as_ref(), &desk.settings.sessions, name).await
            {
                stopped = false;
                tracing::warn!(booking = %ended.id, workload = %name, %error, "a workload of an ended booking could not be stopped");
            }
        }
        if stopped {
            run.sessions_stopped += 1;
        }
    }
    for active in store::bookings_in_state(db, BookingState::Active).await? {
        if !matches!(
            active.stage,
            Stage::Active(
                _,
                Session {
                    started_at: None,
                    ..
                }
            )
        ) {
            continue;
        }
        let settled = if running.contains_key(&active.id) {
            settle::record_start(desk, db, active, now).await
        } else {
            settle::start_session(desk, db, active, now).await
        };
        if matches!(
            settled.stage,
            Stage::Active(
                _,
                Session {
                    started_at: Some(_),
                    ..
                }
            )
        ) {
            run.sessions_started += 1;
        }
    }
    Ok(())
}

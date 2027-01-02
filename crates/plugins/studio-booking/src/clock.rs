use std::collections::{BTreeMap, BTreeSet};

use sqlx::PgPool;
use studio_compute::workload::{Workload, WorkloadPhase};
use studio_ports::metrics::{GpuMetric, MetricsError, RangeQuery};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::aidaptiv;
use crate::deadline::answer;
use crate::desk::Desk;
use crate::domain::booking::Booking;
use crate::domain::drift::booked;
use crate::domain::idle::{LOOK_BACK, idle_for};
use crate::domain::lifecycle::{BookingState, Event, IDLE_LIMIT, Stage};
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
    pub sessions_lost: usize,
    pub sessions_restored: usize,
    pub charged: usize,
}

pub async fn apply_time_rules(
    desk: &Desk,
    db: &PgPool,
    now: OffsetDateTime,
) -> Result<ClockRun, BookingError> {
    let mut run = ClockRun::default();
    for booking in store::bookings_in_state(db, BookingState::Confirmed).await? {
        if moved(desk, db, booking.id, Event::CheckInMissed, now)
            .await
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
        match moved(desk, db, booking.id, event, now)
            .await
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

async fn moved(
    desk: &Desk,
    db: &PgPool,
    id: BookingId,
    event: Event,
    now: OffsetDateTime,
) -> Option<Booking> {
    service::apply_if_due(desk, db, id, event, now)
        .await
        .unwrap_or_else(|error| {
            tracing::error!(booking = %id, %error, "the time rules could not be applied to one booking; they are applied again next minute");
            None
        })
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
    let mut labelled: BTreeMap<BookingId, Vec<&Workload>> = BTreeMap::new();
    for workload in &workloads {
        if let Some(booking) = booked(workload) {
            labelled.entry(booking).or_default().push(workload);
        }
    }
    let ids: Vec<Uuid> = labelled.keys().map(|id| id.as_uuid()).collect();
    for ended in store::bookings_by_id(db, &ids)
        .await?
        .into_iter()
        .filter(|booking| booking.stage.state().is_ended())
    {
        let mut stopped = true;
        for workload in labelled.get(&ended.id).into_iter().flatten() {
            let name = &workload.spec.name;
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
    let active = store::bookings_in_state(db, BookingState::Active).await?;
    let ids: Vec<Uuid> = active.iter().map(|booking| booking.id.as_uuid()).collect();
    let fine_tuning: BTreeSet<BookingId> = aidaptiv::store::rows(db, &ids)
        .await?
        .into_iter()
        .map(|row| row.booking)
        .collect();
    let closed: BTreeSet<BookingId> = store::closed_sessions(db).await?.into_iter().collect();
    for booking in active {
        let Stage::Active(_, session) = booking.stage else {
            continue;
        };
        let running = labelled.get(&booking.id).is_some_and(|workloads| {
            workloads
                .iter()
                .any(|workload| workload.phase == WorkloadPhase::Running)
        });
        let was_started = session.started_at.is_some();
        let settled = if fine_tuning.contains(&booking.id) {
            if was_started {
                continue;
            }
            settle::start_session(desk, db, booking, now).await
        } else if running {
            if was_started && session.lost_at.is_none() {
                continue;
            }
            settle::record_start(desk, db, booking, now).await
        } else if closed.contains(&booking.id) {
            continue;
        } else if was_started {
            let lost = if session.lost_at.is_none() {
                tracing::warn!(booking = %booking.id, "the booked session is no longer running; it is started again and the time it is down is not charged");
                service::apply_if_due(desk, db, booking.id, Event::SessionLost, now)
                    .await?
                    .unwrap_or(booking)
            } else {
                booking
            };
            run.sessions_lost += usize::from(session.lost_at.is_none());
            settle::start_session(desk, db, lost, now).await
        } else {
            settle::start_session(desk, db, booking, now).await
        };
        if let Stage::Active(_, now_session) = settled.stage {
            if now_session.started_at.is_some() && !was_started {
                run.sessions_started += 1;
            }
            if now_session.lost_at.is_none() && session.lost_at.is_some() {
                run.sessions_restored += 1;
            }
        }
    }
    Ok(())
}

use sqlx::PgPool;
use studio_compute::provider::ComputeError;
use studio_compute::workload::WorkloadPhase;
use time::OffsetDateTime;

use crate::aidaptiv;
use crate::deadline::answer;
use crate::desk::Desk;
use crate::domain::booking::Booking;
use crate::domain::lifecycle::{Event, Session, Stage};
use crate::domain::names::Minutes;
use crate::error::BookingError;
use crate::grants::{Charge, GrantError};
use crate::service;
use crate::sessions;
use crate::store;

pub async fn follow_up(desk: &Desk, db: &PgPool, booking: Booking, now: OffsetDateTime) -> Booking {
    match booking.stage {
        Stage::Active(
            _,
            Session {
                started_at: None, ..
            },
        ) => start_session(desk, db, booking, now).await,
        Stage::Completed(..) | Stage::Reclaimed(..) => {
            aidaptiv::stop(desk, db, booking.id, now).await;
            if let Err(error) =
                sessions::stop(desk.compute.as_ref(), &desk.settings.sessions, booking.id).await
            {
                tracing::warn!(booking = %booking.id, %error, "the session could not be stopped; the booking clock retries");
            }
            charge(desk, db, booking, now).await
        }
        _ => booking,
    }
}

pub async fn start_session(
    desk: &Desk,
    db: &PgPool,
    booking: Booking,
    now: OffsetDateTime,
) -> Booking {
    match launch(desk, db, &booking, now).await {
        Ok(true) => record_start(desk, db, booking, now).await,
        Ok(false) => booking,
        Err(error) => {
            tracing::warn!(booking = %booking.id, %error, "the session could not be started; the booking clock retries");
            booking
        }
    }
}

pub async fn record_start(
    desk: &Desk,
    db: &PgPool,
    booking: Booking,
    now: OffsetDateTime,
) -> Booking {
    match service::apply_if_due(desk, db, booking.id, Event::SessionStarted, now).await {
        Ok(Some(started)) => started,
        Ok(None) => booking,
        Err(error) => {
            tracing::warn!(booking = %booking.id, %error, "the session start could not be recorded");
            booking
        }
    }
}

pub async fn charge(desk: &Desk, db: &PgPool, booking: Booking, now: OffsetDateTime) -> Booking {
    let Some(ending) = booking.stage.ending() else {
        return booking;
    };
    if booking.charged {
        return booking;
    }
    let charge = Charge {
        booking: booking.id,
        holder: booking.holder,
        pool: booking.pool,
        minutes: ending.held(),
    };
    match record_charge(desk, db, &charge, now).await {
        Ok(()) => Booking {
            charged: true,
            ..booking
        },
        Err(error) => {
            tracing::warn!(booking = %booking.id, %error, "the held minutes could not be charged; the booking clock retries");
            booking
        }
    }
}

async fn record_charge(
    desk: &Desk,
    db: &PgPool,
    charge: &Charge,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    if charge.minutes > Minutes::ZERO {
        answer(desk.grants.charge(charge), GrantError::Unavailable).await?;
    }
    store::mark_charged(db, charge.booking, now).await
}

pub(crate) async fn launch(
    desk: &Desk,
    db: &PgPool,
    booking: &Booking,
    now: OffsetDateTime,
) -> Result<bool, BookingError> {
    if let Some(row) = aidaptiv::store::row(db, booking.id).await? {
        return aidaptiv::start(desk, db, booking, &row, now)
            .await
            .map(|()| true);
    }
    let slice = booking
        .slice
        .as_ref()
        .and_then(|id| desk.slice(id))
        .ok_or(BookingError::UnknownSlice(booking.id))?;
    let spec = desk
        .settings
        .sessions
        .spec(booking.id, booking.holder, slice)
        .map_err(|error| ComputeError::Rejected(error.to_string()))?;
    Ok(sessions::start(desk.compute.as_ref(), &spec).await? == WorkloadPhase::Running)
}

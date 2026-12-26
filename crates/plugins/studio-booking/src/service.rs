use std::collections::BTreeMap;

use serde::Deserialize;
use sqlx::{PgConnection, PgPool};
use studio_compute::provider::ComputeProvider;
use studio_plugin::UserId;
use time::OffsetDateTime;

use crate::aidaptiv::{self, ClusterAccount};
use crate::capacity::{self, LiveShares};
use crate::deadline::answer;
use crate::desk::Desk;
use crate::domain::booking::{Booking, committed};
use crate::domain::lending::{Loan, LoanStage};
use crate::domain::lifecycle::{self, BookingState, Event, Rejected, SHORTEST_OFFER, Stage};
use crate::domain::names::{BookingId, Minutes, Pool, SliceId};
use crate::domain::slot::TimeSlot;
use crate::error::BookingError;
use crate::grants::{GrantBalance, GrantError};
use crate::lending::{self, Placement};
use crate::sessions::{self, SessionTemplate};
use crate::settle;
use crate::store::{self, Inserted};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HolderAction {
    CheckIn,
    Release,
    Cancel,
    StartSession,
}

impl HolderAction {
    fn event(self) -> Option<Event> {
        match self {
            Self::CheckIn => Some(Event::CheckIn),
            Self::Release => Some(Event::Release),
            Self::Cancel => Some(Event::Cancel),
            Self::StartSession => None,
        }
    }
}

pub async fn book(
    desk: &Desk,
    db: &PgPool,
    holder: UserId,
    pool: Pool,
    starts_at: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<Booking, BookingError> {
    book_as(desk, db, holder, pool, starts_at, now, None).await
}

pub async fn book_as(
    desk: &Desk,
    db: &PgPool,
    holder: UserId,
    pool: Pool,
    starts_at: OffsetDateTime,
    now: OffsetDateTime,
    aidaptiv: Option<&ClusterAccount>,
) -> Result<Booking, BookingError> {
    let slot = desk.settings.grid(pool).bookable(starts_at, now)?;
    crate::reconcile::seed_slices(desk, db, now).await?;
    let mut live: BTreeMap<SliceId, Option<LiveShares>> = BTreeMap::new();
    for _ in 0..=desk.settings.slices.len() {
        let mut transaction = db.begin().await?;
        require(
            available(desk, &mut transaction, holder, pool, now).await?,
            slot.minutes(),
        )?;
        let id = BookingId::generate();
        let Some(placement) = lending::place(desk, &mut transaction, pool, slot, id, now).await?
        else {
            return Err(BookingError::NoFreeSlice(pool));
        };
        let (slice, lender) = match placement {
            Placement::Own(slice) => (slice, None),
            Placement::Borrowed { .. } if aidaptiv.is_some() => {
                return Err(BookingError::NoFreeSlice(pool));
            }
            Placement::Borrowed { slice, lender } => (slice, Some(lender)),
        };
        if let Some(configured) = desk.slice(&slice) {
            if !live.contains_key(&slice) {
                live.insert(slice.clone(), capacity::live_shares(desk, configured).await);
            }
            if let Some(Some(shares)) = live.get(&slice) {
                let live_states = [BookingState::Confirmed, BookingState::Active];
                if !capacity::fits(
                    &mut transaction,
                    configured,
                    shares,
                    &live_states,
                    slot.start(),
                    slot.end(),
                    None,
                )
                .await?
                {
                    return Err(if shares.held_elsewhere == 0 {
                        BookingError::NoFreeSlice(pool)
                    } else {
                        BookingError::SharesInUse {
                            node: configured.node.to_string(),
                            held_elsewhere: shares.held_elsewhere,
                        }
                    });
                }
            }
        }
        let booking = Booking {
            id,
            holder,
            pool,
            slice: Some(slice.clone()),
            stage: Stage::Confirmed(slot),
            charged: false,
            created_at: now,
        };
        match store::insert_booking(&mut *transaction, &booking, now).await? {
            Inserted::Booked => {
                store::insert_transition(
                    &mut *transaction,
                    booking.id,
                    None,
                    BookingState::Confirmed,
                    Some(holder),
                    now,
                )
                .await?;
                if let Some(account) = aidaptiv {
                    aidaptiv::store::insert(
                        &mut *transaction,
                        &aidaptiv::new_row(booking.id, account),
                        now,
                    )
                    .await?;
                }
                if let Some(lender) = lender {
                    let loan = Loan {
                        booking: booking.id,
                        borrower: holder,
                        borrower_pool: pool,
                        lender_pool: lender,
                        slice,
                        starts_at: slot.start(),
                        ends_at: slot.end(),
                        stage: LoanStage::Lent,
                    };
                    lending::store::insert_loan(&mut *transaction, &loan, now).await?;
                    lending::record_start(&mut transaction, booking.id, holder, now).await?;
                }
                transaction.commit().await?;
                return Ok(booking);
            }
            Inserted::Contended => {}
            Inserted::AlreadyWaiting => return Err(BookingError::AlreadyWaiting),
        }
    }
    Err(BookingError::NoFreeSlice(pool))
}

pub async fn join_standby(
    desk: &Desk,
    db: &PgPool,
    holder: UserId,
    pool: Pool,
    now: OffsetDateTime,
) -> Result<Booking, BookingError> {
    let mut transaction = db.begin().await?;
    require(
        available(desk, &mut transaction, holder, pool, now).await?,
        Minutes::of(SHORTEST_OFFER),
    )?;
    let booking = Booking {
        id: BookingId::generate(),
        holder,
        pool,
        slice: None,
        stage: Stage::Standby,
        charged: false,
        created_at: now,
    };
    match store::insert_booking(&mut *transaction, &booking, now).await? {
        Inserted::Booked => {
            store::insert_transition(
                &mut *transaction,
                booking.id,
                None,
                BookingState::Standby,
                Some(holder),
                now,
            )
            .await?;
            transaction.commit().await?;
            Ok(booking)
        }
        Inserted::Contended => Err(BookingError::NoFreeSlice(pool)),
        Inserted::AlreadyWaiting => Err(BookingError::AlreadyWaiting),
    }
}

pub async fn act(
    desk: &Desk,
    db: &PgPool,
    holder: UserId,
    pool: Pool,
    id: BookingId,
    action: HolderAction,
    now: OffsetDateTime,
) -> Result<Booking, BookingError> {
    let mut transaction = db.begin().await?;
    let booking = store::booking_for_update(&mut *transaction, id)
        .await?
        .filter(|booking| booking.holder == holder && booking.pool == pool)
        .ok_or(BookingError::NotFound(id))?;
    let Some(event) = action.event() else {
        transaction.commit().await?;
        return start_session_again(desk, db, booking, now).await;
    };
    if event == Event::CheckIn {
        check_in_fits(desk, &mut transaction, &booking, now).await?;
    }
    let moved = transition(desk, &mut transaction, booking, event, Some(holder), now).await?;
    transaction.commit().await?;
    Ok(settle::follow_up(desk, db, moved, now).await)
}

async fn check_in_fits(
    desk: &Desk,
    connection: &mut PgConnection,
    booking: &Booking,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    let Some(slice) = booking.slice.as_ref().and_then(|id| desk.slice(id)) else {
        return Ok(());
    };
    let Some(shares) = capacity::live_shares(desk, slice).await else {
        return Ok(());
    };
    let started = [BookingState::Active];
    if capacity::fits(
        connection,
        slice,
        &shares,
        &started,
        now,
        now.saturating_add(time::Duration::MINUTE),
        Some(booking.id),
    )
    .await?
    {
        Ok(())
    } else {
        Err(BookingError::CheckInBlocked {
            node: slice.node.to_string(),
        })
    }
}

async fn start_session_again(
    desk: &Desk,
    db: &PgPool,
    booking: Booking,
    now: OffsetDateTime,
) -> Result<Booking, BookingError> {
    if !matches!(booking.stage, Stage::Active(..)) {
        return Err(Rejected::NotAllowed {
            state: booking.stage.state(),
            action: "given a new session",
        }
        .into());
    }
    store::set_session_closed(db, booking.id, false, now).await?;
    if settle::launch(desk, db, &booking, now).await? {
        return Ok(settle::record_start(desk, db, booking, now).await);
    }
    Ok(booking)
}

pub async fn close_session(
    db: &PgPool,
    compute: &dyn ComputeProvider,
    template: &SessionTemplate,
    id: BookingId,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    if crate::cards::store::close_session(db, id, now).await? {
        return Ok(sessions::stop(compute, template, id).await?);
    }
    store::set_session_closed(db, id, true, now).await?;
    Ok(sessions::stop(compute, template, id).await?)
}

pub async fn stop_for_admin(
    desk: &Desk,
    db: &PgPool,
    admin: UserId,
    id: BookingId,
    now: OffsetDateTime,
) -> Result<Booking, BookingError> {
    let mut transaction = db.begin().await?;
    let booking = store::booking_for_update(&mut *transaction, id)
        .await?
        .ok_or(BookingError::NotFound(id))?;
    let event = match booking.stage {
        Stage::Active(..) => Event::Release,
        _ => Event::Cancel,
    };
    let moved = transition(desk, &mut transaction, booking, event, Some(admin), now).await?;
    transaction.commit().await?;
    Ok(settle::follow_up(desk, db, moved, now).await)
}

pub(crate) async fn apply_if_due(
    desk: &Desk,
    db: &PgPool,
    id: BookingId,
    event: Event,
    now: OffsetDateTime,
) -> Result<Option<Booking>, BookingError> {
    let mut transaction = db.begin().await?;
    let Some(current) = store::booking_for_update(&mut *transaction, id).await? else {
        return Ok(None);
    };
    match transition(desk, &mut transaction, current, event, None, now).await {
        Ok(moved) => {
            transaction.commit().await?;
            Ok(Some(moved))
        }
        Err(BookingError::Rejected(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) async fn available(
    desk: &Desk,
    connection: &mut PgConnection,
    holder: UserId,
    pool: Pool,
    now: OffsetDateTime,
) -> Result<Minutes, BookingError> {
    minutes_left(desk.grants.as_ref(), connection, holder, pool, now).await
}

pub async fn minutes_left(
    grants: &dyn GrantBalance,
    connection: &mut PgConnection,
    holder: UserId,
    pool: Pool,
    now: OffsetDateTime,
) -> Result<Minutes, BookingError> {
    let remaining = answer(grants.remaining(holder, pool), GrantError::Unavailable).await?;
    let mine = store::holder_bookings(&mut *connection, holder, pool, now).await?;
    Ok(remaining.saturating_sub(committed(&mine)))
}

async fn transition(
    desk: &Desk,
    connection: &mut PgConnection,
    booking: Booking,
    event: Event,
    actor: Option<UserId>,
    now: OffsetDateTime,
) -> Result<Booking, BookingError> {
    let from = booking.stage.state();
    let was_live = matches!(booking.stage, Stage::Confirmed(_) | Stage::Active(..));
    let moved = Booking {
        stage: lifecycle::next(booking.stage, event, now)?,
        ..booking
    };
    store::save_booking(&mut *connection, &moved, now).await?;
    if moved.stage.state() != from {
        store::insert_transition(
            &mut *connection,
            moved.id,
            Some(from),
            moved.stage.state(),
            actor,
            now,
        )
        .await?;
    }
    if moved.stage.state().is_ended() {
        lending::close(&mut *connection, moved.id, now).await?;
    }
    if let (true, Some(slice), Some(freed)) =
        (was_live, &moved.slice, moved.stage.frees_slot_early(now))
    {
        let owner = desk.slice(slice).map_or(moved.pool, |owned| owned.pool);
        offer(desk, connection, owner, slice, freed, now).await?;
    }
    Ok(moved)
}

async fn offer(
    desk: &Desk,
    connection: &mut PgConnection,
    pool: Pool,
    slice: &SliceId,
    freed: TimeSlot,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    for waiting in store::standby_queue(&mut *connection, pool).await? {
        if available(desk, connection, waiting.holder, pool, now).await? < freed.minutes() {
            continue;
        }
        let offered = Booking {
            slice: Some(slice.clone()),
            stage: lifecycle::next(waiting.stage, Event::Offer(freed), now)?,
            ..waiting
        };
        store::save_booking(&mut *connection, &offered, now).await?;
        store::insert_transition(
            &mut *connection,
            offered.id,
            Some(BookingState::Standby),
            offered.stage.state(),
            None,
            now,
        )
        .await?;
        return Ok(());
    }
    Ok(())
}

pub(crate) fn require(available: Minutes, needed: Minutes) -> Result<(), BookingError> {
    if available >= needed {
        Ok(())
    } else {
        Err(BookingError::NotEnoughHours {
            needed,
            remaining: available,
        })
    }
}

pub async fn live_bookings(db: &PgPool) -> Result<Vec<String>, BookingError> {
    let running = store::bookings_in_state(db, BookingState::Active)
        .await?
        .len();
    let booked = store::bookings_in_state(db, BookingState::Confirmed)
        .await?
        .len();
    let mut work = Vec::new();
    match running {
        0 => {}
        1 => work.push(
            "1 booked GPU session is running. It keeps running until its booking ends.".to_owned(),
        ),
        many => work.push(format!(
            "{many} booked GPU sessions are running. They keep running until their bookings end."
        )),
    }
    match booked {
        0 => {}
        1 => work.push("1 booking has not started yet. It is released if nobody checks in, because check-in closes while booking is off.".to_owned()),
        many => work.push(format!("{many} bookings have not started yet. They are released if nobody checks in, because check-in closes while booking is off.")),
    }
    Ok(work)
}

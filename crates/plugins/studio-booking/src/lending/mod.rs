pub(crate) mod store;

use sqlx::{PgConnection, PgPool};
use studio_db::audit::{AuditId, NewAuditEvent};
use studio_plugin::UserId;
use time::{Duration, OffsetDateTime};

use crate::desk::Desk;
use crate::domain::booking::Booking;
use crate::domain::lending::{
    Loan, LoanEvent, Switches, lender_for, next as next_loan, notice_fits_before, size_needed,
};
use crate::domain::lifecycle::{Event, next};
use crate::domain::names::{BookingId, Pool, SliceId};
use crate::domain::slot::TimeSlot;
use crate::error::BookingError;
use crate::store as bookings;

const LOANS_SHOWN_FOR: Duration = Duration::days(30);
const AUDIT_METHOD: &str = "LENDING";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Placement {
    Own(SliceId),
    Borrowed { slice: SliceId, lender: Pool },
}

pub async fn switches(db: &PgPool) -> Result<Switches, BookingError> {
    store::switches(db).await
}

pub async fn loan_of(db: &PgPool, booking: BookingId) -> Result<Option<Loan>, BookingError> {
    Ok(store::loans_for(db, &[booking.as_uuid()])
        .await?
        .into_iter()
        .next())
}

pub async fn loans(db: &PgPool, now: OffsetDateTime) -> Result<Vec<Loan>, BookingError> {
    store::recent_loans(db, now - LOANS_SHOWN_FOR).await
}

pub async fn set_switch(
    db: &PgPool,
    admin: UserId,
    lender: Pool,
    enabled: bool,
    now: OffsetDateTime,
) -> Result<Switches, BookingError> {
    let mut transaction = db.begin().await?;
    store::set_switch(&mut *transaction, lender, enabled, admin, now).await?;
    let state = if enabled { "on" } else { "off" };
    audit(
        &mut transaction,
        Some(admin),
        &format!("lending-{}-{state}-{}", lender.noun(), now.unix_timestamp()),
        &format!("/booking/lending/{}/{state}", lender.noun()),
        now,
    )
    .await?;
    let switches = store::switches(&mut *transaction).await?;
    transaction.commit().await?;
    Ok(switches)
}

pub(crate) async fn place(
    desk: &Desk,
    connection: &mut PgConnection,
    pool: Pool,
    slot: TimeSlot,
    booking: BookingId,
    now: OffsetDateTime,
) -> Result<Option<Placement>, BookingError> {
    if let Some(slice) = bookings::free_slice(&mut *connection, pool, slot, 0).await? {
        return Ok(Some(Placement::Own(slice)));
    }
    if notice_fits_before(slot.start(), now)
        && let Some(slice) = take_back(connection, pool, slot, booking, now).await?
    {
        return Ok(Some(Placement::Own(slice)));
    }
    borrow(desk, connection, pool, slot).await
}

pub(crate) async fn record_start(
    connection: &mut PgConnection,
    booking: BookingId,
    borrower: UserId,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    audit(
        connection,
        Some(borrower),
        &loan_request(booking),
        &loan_path(booking, "started"),
        now,
    )
    .await
}

pub(crate) async fn close(
    connection: &mut PgConnection,
    booking: BookingId,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    if store::end_loan(&mut *connection, booking, now).await? {
        audit(
            connection,
            None,
            &loan_request(booking),
            &loan_path(booking, "ended"),
            now,
        )
        .await?;
    }
    Ok(())
}

async fn borrow(
    desk: &Desk,
    connection: &mut PgConnection,
    pool: Pool,
    slot: TimeSlot,
) -> Result<Option<Placement>, BookingError> {
    let switches = store::switches(&mut *connection).await?;
    let Some(lender) = lender_for(pool, switches) else {
        return Ok(None);
    };
    let needed = size_needed(&desk.settings.slices, pool).map_or(0, |size| i32::from(size.get()));
    Ok(bookings::free_slice(&mut *connection, lender, slot, needed)
        .await?
        .map(|slice| Placement::Borrowed { slice, lender }))
}

async fn take_back(
    connection: &mut PgConnection,
    pool: Pool,
    slot: TimeSlot,
    owner_booking: BookingId,
    now: OffsetDateTime,
) -> Result<Option<SliceId>, BookingError> {
    let Some(blocking) = store::blocking_loans(&mut *connection, pool, slot)
        .await?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    for id in blocking.bookings {
        give_notice(connection, id, owner_booking, now).await?;
    }
    Ok(Some(blocking.slice))
}

async fn give_notice(
    connection: &mut PgConnection,
    id: BookingId,
    owner_booking: BookingId,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    let Some(loan) = store::open_loan(&mut *connection, id).await? else {
        return Ok(());
    };
    let notice = next_loan(loan.stage, LoanEvent::GiveNotice, now);
    let Some(booking) = bookings::booking_for_update(&mut *connection, id).await? else {
        return Ok(());
    };
    let from = booking.stage.state();
    let Ok(stage) = next(booking.stage, Event::Recall, now) else {
        return Ok(());
    };
    let recalled = Booking { stage, ..booking };
    bookings::save_booking(&mut *connection, &recalled, now).await?;
    if recalled.stage.state() != from {
        bookings::insert_transition(
            &mut *connection,
            id,
            Some(from),
            recalled.stage.state(),
            None,
            now,
        )
        .await?;
    }
    if let Ok(stage) = notice {
        store::give_notice(&mut *connection, id, stage, owner_booking, now).await?;
        audit(
            connection,
            None,
            &loan_request(id),
            &loan_path(id, "notice"),
            now,
        )
        .await?;
    }
    if recalled.stage.state().is_ended() {
        close(connection, id, now).await?;
    }
    Ok(())
}

async fn audit(
    connection: &mut PgConnection,
    actor: Option<UserId>,
    request_id: &str,
    path: &str,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    let id = AuditId::generate();
    studio_db::store::begin_audit(
        &mut *connection,
        &NewAuditEvent {
            id,
            request_id,
            actor: actor.map(UserId::as_uuid),
            method: AUDIT_METHOD,
            path,
            plugin: Some("booking"),
            at: now,
        },
    )
    .await?;
    studio_db::store::finish_audit(&mut *connection, id, 200, now).await?;
    Ok(())
}

fn loan_request(booking: BookingId) -> String {
    format!("loan-{booking}")
}

fn loan_path(booking: BookingId, what: &str) -> String {
    format!("/booking/loans/{booking}/{what}")
}

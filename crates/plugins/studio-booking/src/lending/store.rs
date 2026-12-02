use sqlx::PgExecutor;
use studio_plugin::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::lending::{Loan, LoanStage, Switches};
use crate::domain::names::{BookingId, Pool, SliceId};
use crate::domain::slot::TimeSlot;
use crate::error::BookingError;

struct LoanRow {
    booking_id: Uuid,
    borrower_id: Uuid,
    borrower_pool: Pool,
    lender_pool: Pool,
    slice_id: String,
    starts_at: OffsetDateTime,
    ends_at: OffsetDateTime,
    notice_at: Option<OffsetDateTime>,
    stops_at: Option<OffsetDateTime>,
    ended_at: Option<OffsetDateTime>,
}

struct SwitchRow {
    lender: Pool,
    enabled: bool,
}

pub struct Blocking {
    pub slice: SliceId,
    pub bookings: Vec<BookingId>,
}

pub async fn switches(executor: impl PgExecutor<'_>) -> Result<Switches, BookingError> {
    let rows = sqlx::query_as!(
        SwitchRow,
        r#"SELECT lender AS "lender: Pool", enabled FROM booking_lending_switches"#
    )
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().fold(Switches::default(), |switches, row| {
        switches.with(row.lender, row.enabled)
    }))
}

pub async fn set_switch(
    executor: impl PgExecutor<'_>,
    lender: Pool,
    enabled: bool,
    admin: UserId,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        "UPDATE booking_lending_switches
         SET enabled = $2, changed_by = $3, changed_at = $4, updated_at = $4
         WHERE lender = $1",
        lender as Pool,
        enabled,
        admin.as_uuid(),
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn insert_loan(
    executor: impl PgExecutor<'_>,
    loan: &Loan,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        r#"INSERT INTO booking_loans
               (id, booking_id, borrower_id, borrower_pool, lender_pool, slice_id, starts_at,
                ends_at, created_at, updated_at)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9)"#,
        Uuid::now_v7(),
        loan.booking.as_uuid(),
        loan.borrower.as_uuid(),
        loan.borrower_pool as Pool,
        loan.lender_pool as Pool,
        loan.slice.as_str(),
        loan.starts_at,
        loan.ends_at,
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn blocking_loans(
    executor: impl PgExecutor<'_>,
    pool: Pool,
    slot: TimeSlot,
) -> Result<Vec<Blocking>, BookingError> {
    let rows = sqlx::query!(
        r#"SELECT candidate.id AS "slice_id!", held.id AS "booking_id!"
           FROM booking_slices candidate
           JOIN booking_bookings held
             ON held.slice_id = candidate.id
            AND held.state IN ('confirmed', 'active')
            AND held.starts_at < $3 AND held.ends_at > $2
           JOIN booking_loans loan ON loan.booking_id = held.id AND loan.ended_at IS NULL
           WHERE candidate.pool = $1 AND candidate.bookable AND candidate.in_service
             AND NOT EXISTS (
                 SELECT 1 FROM booking_bookings other
                 WHERE other.slice_id = candidate.id
                   AND other.state IN ('confirmed', 'active')
                   AND other.starts_at < $3 AND other.ends_at > $2
                   AND NOT EXISTS (
                       SELECT 1 FROM booking_loans lent
                       WHERE lent.booking_id = other.id AND lent.ended_at IS NULL))
           ORDER BY candidate.id, held.starts_at"#,
        pool as Pool,
        slot.start(),
        slot.end(),
    )
    .fetch_all(executor)
    .await?;
    let mut found: Vec<Blocking> = Vec::new();
    for row in rows {
        let slice =
            SliceId::new(row.slice_id).map_err(|invalid| BookingError::CorruptSlice(invalid.0))?;
        let booking = BookingId::from_uuid(row.booking_id);
        match found.last_mut() {
            Some(last) if last.slice == slice => last.bookings.push(booking),
            _ => found.push(Blocking {
                slice,
                bookings: vec![booking],
            }),
        }
    }
    Ok(found)
}

pub async fn give_notice(
    executor: impl PgExecutor<'_>,
    booking: BookingId,
    notice: LoanStage,
    owner_booking: BookingId,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    let LoanStage::Noticed { at, stops_at } = notice else {
        return Ok(());
    };
    sqlx::query!(
        "UPDATE booking_loans
         SET notice_at = $2, stops_at = $3, notice_for_booking_id = $4, updated_at = $5
         WHERE booking_id = $1 AND ended_at IS NULL AND notice_at IS NULL",
        booking.as_uuid(),
        at,
        stops_at,
        owner_booking.as_uuid(),
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn end_loan(
    executor: impl PgExecutor<'_>,
    booking: BookingId,
    now: OffsetDateTime,
) -> Result<bool, BookingError> {
    let ended = sqlx::query!(
        "UPDATE booking_loans SET ended_at = $2, updated_at = $2
         WHERE booking_id = $1 AND ended_at IS NULL",
        booking.as_uuid(),
        now,
    )
    .execute(executor)
    .await?;
    Ok(ended.rows_affected() > 0)
}

pub async fn open_loan(
    executor: impl PgExecutor<'_>,
    booking: BookingId,
) -> Result<Option<Loan>, BookingError> {
    sqlx::query_as!(
        LoanRow,
        r#"SELECT booking_id, borrower_id, borrower_pool AS "borrower_pool: Pool",
                  lender_pool AS "lender_pool: Pool", slice_id, starts_at, ends_at, notice_at,
                  stops_at, ended_at
           FROM booking_loans
           WHERE booking_id = $1 AND ended_at IS NULL"#,
        booking.as_uuid(),
    )
    .fetch_optional(executor)
    .await?
    .map(loan)
    .transpose()
}

pub async fn loans_for(
    executor: impl PgExecutor<'_>,
    bookings: &[Uuid],
) -> Result<Vec<Loan>, BookingError> {
    sqlx::query_as!(
        LoanRow,
        r#"SELECT booking_id, borrower_id, borrower_pool AS "borrower_pool: Pool",
                  lender_pool AS "lender_pool: Pool", slice_id, starts_at, ends_at, notice_at,
                  stops_at, ended_at
           FROM booking_loans
           WHERE booking_id = ANY($1)"#,
        bookings,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(loan)
    .collect()
}

pub async fn recent_loans(
    executor: impl PgExecutor<'_>,
    since: OffsetDateTime,
) -> Result<Vec<Loan>, BookingError> {
    sqlx::query_as!(
        LoanRow,
        r#"SELECT booking_id, borrower_id, borrower_pool AS "borrower_pool: Pool",
                  lender_pool AS "lender_pool: Pool", slice_id, starts_at, ends_at, notice_at,
                  stops_at, ended_at
           FROM booking_loans
           WHERE ended_at IS NULL OR ended_at >= $1
           ORDER BY starts_at DESC, booking_id
           LIMIT 200"#,
        since,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(loan)
    .collect()
}

fn loan(row: LoanRow) -> Result<Loan, BookingError> {
    let slice =
        SliceId::new(row.slice_id).map_err(|invalid| BookingError::CorruptSlice(invalid.0))?;
    let stage = match (row.ended_at, row.notice_at, row.stops_at) {
        (Some(at), _, _) => LoanStage::Ended { at },
        (None, Some(at), Some(stops_at)) => LoanStage::Noticed { at, stops_at },
        _ => LoanStage::Lent,
    };
    Ok(Loan {
        booking: BookingId::from_uuid(row.booking_id),
        borrower: UserId::from_uuid(row.borrower_id),
        borrower_pool: row.borrower_pool,
        lender_pool: row.lender_pool,
        slice,
        starts_at: row.starts_at,
        ends_at: row.ends_at,
        stage,
    })
}

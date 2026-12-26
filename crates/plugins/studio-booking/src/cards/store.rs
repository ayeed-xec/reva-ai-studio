use sqlx::{PgConnection, PgExecutor};
use studio_plugin::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::cards::{CardState, Hold, Size};
use crate::domain::names::{BookingId, SliceId};
use crate::domain::slot::TimeSlot;
use crate::error::BookingError;

#[derive(sqlx::FromRow)]
pub struct CardRow {
    pub id: String,
    pub state: CardState,
    pub layout: Option<Size>,
    pub engine: Option<String>,
    pub changed_at: OffsetDateTime,
}

#[derive(sqlx::FromRow)]
pub struct HoldRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub card_id: String,
    pub size: Size,
    pub lab: bool,
    pub starts_at: OffsetDateTime,
    pub ends_at: OffsetDateTime,
    pub session_started_at: Option<OffsetDateTime>,
    pub failure: Option<String>,
}

impl HoldRow {
    pub fn id(&self) -> BookingId {
        BookingId::from_uuid(self.id)
    }

    pub fn hold(&self) -> Result<Hold, BookingError> {
        Ok(Hold {
            card: SliceId::new(self.card_id.clone())
                .map_err(|invalid| BookingError::CorruptSlice(invalid.0))?,
            size: self.size,
            slot: TimeSlot::new(self.starts_at, self.ends_at).map_err(|_| {
                BookingError::Corrupt {
                    booking: self.id(),
                    detail: "a card booking that ends before it starts",
                }
            })?,
            lab: self.lab,
        })
    }
}

const HOLDS: &str =
    "SELECT id, user_id, card_id, size, lab, starts_at, ends_at, session_started_at,
            failure
     FROM booking_card_holds";

pub struct NewHold<'a> {
    pub id: BookingId,
    pub user: UserId,
    pub hold: &'a Hold,
    pub students: Option<i32>,
}

pub async fn lock(connection: &mut PgConnection) -> Result<(), BookingError> {
    sqlx::query!("SELECT pg_advisory_xact_lock(hashtext('booking-cards'))")
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn ensure_cards(
    executor: impl PgExecutor<'_>,
    ids: &[String],
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        "INSERT INTO booking_cards (id, state, layout, changed_at, created_at, updated_at)
         SELECT id, 'serving', NULL, $2, $2, $2 FROM unnest($1::text[]) AS id
         ON CONFLICT (id) DO NOTHING",
        ids,
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn cards(executor: impl PgExecutor<'_>) -> Result<Vec<CardRow>, BookingError> {
    Ok(sqlx::query_as(
        "SELECT id, state, layout, engine, changed_at FROM booking_cards ORDER BY id",
    )
    .fetch_all(executor)
    .await?)
}

pub async fn save_card(
    executor: impl PgExecutor<'_>,
    id: &str,
    state: CardState,
    layout: Option<Size>,
    engine: Option<&str>,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query(
        "UPDATE booking_cards SET state = $2, layout = $3, engine = $4, changed_at = $5,
                updated_at = $5
         WHERE id = $1",
    )
    .bind(id)
    .bind(state)
    .bind(layout)
    .bind(engine)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn open_holds(executor: impl PgExecutor<'_>) -> Result<Vec<HoldRow>, BookingError> {
    Ok(sqlx::query_as(&format!(
        "{HOLDS} WHERE ended_at IS NULL ORDER BY starts_at, id"
    ))
    .fetch_all(executor)
    .await?)
}

pub async fn my_holds(
    executor: impl PgExecutor<'_>,
    user: UserId,
    now: OffsetDateTime,
) -> Result<Vec<HoldRow>, BookingError> {
    Ok(sqlx::query_as(&format!(
        "{HOLDS} WHERE user_id = $1
           AND (ended_at IS NULL OR (failure IS NOT NULL AND ends_at > $2))
         ORDER BY starts_at, id"
    ))
    .bind(user.as_uuid())
    .bind(now)
    .fetch_all(executor)
    .await?)
}

pub async fn fail_hold(
    executor: impl PgExecutor<'_>,
    id: BookingId,
    failure: &str,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query(
        "UPDATE booking_card_holds SET ended_at = $3, failure = $2, updated_at = $3
         WHERE id = $1 AND ended_at IS NULL",
    )
    .bind(id.as_uuid())
    .bind(failure)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn insert_hold(
    executor: impl PgExecutor<'_>,
    new: &NewHold<'_>,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        r#"INSERT INTO booking_card_holds
               (id, user_id, card_id, size, lab, students, starts_at, ends_at, created_at,
                updated_at)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9)"#,
        new.id.as_uuid(),
        new.user.as_uuid(),
        new.hold.card.as_str(),
        new.hold.size as Size,
        new.hold.lab,
        new.students,
        new.hold.slot.start(),
        new.hold.slot.end(),
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn end_hold(
    executor: impl PgExecutor<'_>,
    id: BookingId,
    user: Option<UserId>,
    now: OffsetDateTime,
) -> Result<bool, BookingError> {
    let ended = sqlx::query!(
        "UPDATE booking_card_holds SET ended_at = $3, updated_at = $3
         WHERE id = $1 AND ended_at IS NULL AND ($2::uuid IS NULL OR user_id = $2)",
        id.as_uuid(),
        user.map(UserId::as_uuid),
        now,
    )
    .execute(executor)
    .await?;
    Ok(ended.rows_affected() > 0)
}

pub async fn end_finished(
    executor: impl PgExecutor<'_>,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        "UPDATE booking_card_holds SET ended_at = ends_at, updated_at = $1
         WHERE ended_at IS NULL AND ends_at <= $1",
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn session_started(
    executor: impl PgExecutor<'_>,
    id: BookingId,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        "UPDATE booking_card_holds SET session_started_at = $2, updated_at = $2 WHERE id = $1",
        id.as_uuid(),
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn close_session(
    executor: impl PgExecutor<'_>,
    id: BookingId,
    now: OffsetDateTime,
) -> Result<bool, BookingError> {
    let closed = sqlx::query(
        "UPDATE booking_card_holds SET session_closed_at = $2, updated_at = $2
         WHERE id = $1 AND ended_at IS NULL",
    )
    .bind(id.as_uuid())
    .bind(now)
    .execute(executor)
    .await?;
    Ok(closed.rows_affected() > 0)
}

pub async fn closed_sessions(executor: impl PgExecutor<'_>) -> Result<Vec<Uuid>, BookingError> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM booking_card_holds
         WHERE ended_at IS NULL AND session_closed_at IS NOT NULL",
    )
    .fetch_all(executor)
    .await?)
}

pub async fn cards_of(
    executor: impl PgExecutor<'_>,
    holds: &[Uuid],
) -> Result<Vec<(Uuid, String)>, BookingError> {
    Ok(
        sqlx::query_as("SELECT id, card_id FROM booking_card_holds WHERE id = ANY($1)")
            .bind(holds)
            .fetch_all(executor)
            .await?,
    )
}

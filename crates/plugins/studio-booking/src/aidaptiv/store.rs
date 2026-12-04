use sqlx::PgExecutor;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::names::BookingId;
use crate::error::BookingError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AidaptivRow {
    pub booking: BookingId,
    pub rancher_user_id: String,
    pub cluster_username: String,
    pub pod_name: String,
    pub offload_claim: Option<String>,
    pub started_at: Option<OffsetDateTime>,
    pub stopped_at: Option<OffsetDateTime>,
    pub problem: Option<String>,
}

struct Row {
    booking_id: Uuid,
    rancher_user_id: String,
    cluster_username: String,
    pod_name: String,
    offload_claim: Option<String>,
    started_at: Option<OffsetDateTime>,
    stopped_at: Option<OffsetDateTime>,
    problem: Option<String>,
}

impl From<Row> for AidaptivRow {
    fn from(row: Row) -> Self {
        Self {
            booking: BookingId::from_uuid(row.booking_id),
            rancher_user_id: row.rancher_user_id,
            cluster_username: row.cluster_username,
            pod_name: row.pod_name,
            offload_claim: row.offload_claim,
            started_at: row.started_at,
            stopped_at: row.stopped_at,
            problem: row.problem,
        }
    }
}

pub(crate) async fn insert(
    executor: impl PgExecutor<'_>,
    row: &AidaptivRow,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        r#"INSERT INTO booking_aidaptiv
               (booking_id, rancher_user_id, cluster_username, pod_name, created_at, updated_at)
           VALUES ($1, $2, $3, $4, $5, $5)"#,
        row.booking.as_uuid(),
        row.rancher_user_id,
        row.cluster_username,
        row.pod_name,
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn row(
    executor: impl PgExecutor<'_>,
    booking: BookingId,
) -> Result<Option<AidaptivRow>, BookingError> {
    Ok(sqlx::query_as!(
        Row,
        r#"SELECT booking_id, rancher_user_id, cluster_username, pod_name, offload_claim,
                  started_at, stopped_at, problem
           FROM booking_aidaptiv
           WHERE booking_id = $1"#,
        booking.as_uuid(),
    )
    .fetch_optional(executor)
    .await?
    .map(AidaptivRow::from))
}

pub(crate) async fn rows(
    executor: impl PgExecutor<'_>,
    bookings: &[Uuid],
) -> Result<Vec<AidaptivRow>, BookingError> {
    Ok(sqlx::query_as!(
        Row,
        r#"SELECT booking_id, rancher_user_id, cluster_username, pod_name, offload_claim,
                  started_at, stopped_at, problem
           FROM booking_aidaptiv
           WHERE booking_id = ANY($1)"#,
        bookings,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(AidaptivRow::from)
    .collect())
}

pub(crate) async fn ended_but_running(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<AidaptivRow>, BookingError> {
    Ok(sqlx::query_as!(
        Row,
        r#"SELECT session.booking_id, session.rancher_user_id, session.cluster_username,
                  session.pod_name, session.offload_claim, session.started_at,
                  session.stopped_at, session.problem
           FROM booking_aidaptiv session
           JOIN booking_bookings booking ON booking.id = session.booking_id
           WHERE session.started_at IS NOT NULL
             AND session.stopped_at IS NULL
             AND booking.state NOT IN ('standby', 'confirmed', 'active')"#,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(AidaptivRow::from)
    .collect())
}

pub(crate) async fn mark_started(
    executor: impl PgExecutor<'_>,
    booking: BookingId,
    offload_claim: Option<&str>,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        r#"UPDATE booking_aidaptiv
           SET offload_claim = COALESCE($2, offload_claim),
               started_at = COALESCE(started_at, $3),
               problem = NULL,
               updated_at = $3
           WHERE booking_id = $1"#,
        booking.as_uuid(),
        offload_claim,
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn note_problem(
    executor: impl PgExecutor<'_>,
    booking: BookingId,
    problem: &str,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        "UPDATE booking_aidaptiv SET problem = $2, updated_at = $3 WHERE booking_id = $1",
        booking.as_uuid(),
        problem,
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn mark_stopped(
    executor: impl PgExecutor<'_>,
    booking: BookingId,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    sqlx::query!(
        r#"UPDATE booking_aidaptiv SET stopped_at = $2, updated_at = $2
           WHERE booking_id = $1 AND stopped_at IS NULL"#,
        booking.as_uuid(),
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

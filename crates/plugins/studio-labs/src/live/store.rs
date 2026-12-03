use sqlx::PgExecutor;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::capacity::ClassSlot;

pub(crate) async fn assignments_in_session(
    executor: impl PgExecutor<'_>,
    slot: &ClassSlot,
) -> Result<Vec<Uuid>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT id FROM labs_assignments
         WHERE cohort_id = $1 AND (class_slot_id = $2 OR (opens_at < $4 AND due_at > $3))",
        slot.cohort.as_uuid(),
        slot.id.as_uuid(),
        slot.period.starts_at(),
        slot.period.ends_at(),
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(|row| row.id)
    .collect())
}

pub(crate) async fn running_session(
    executor: impl PgExecutor<'_>,
    batches: &[Uuid],
    now: OffsetDateTime,
) -> Result<Option<Uuid>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT id FROM labs_class_slots
         WHERE cohort_id = ANY($1) AND starts_at <= $2 AND $2 < ends_at
         ORDER BY starts_at, id
         LIMIT 1",
        batches,
        now,
    )
    .fetch_optional(executor)
    .await?
    .map(|row| row.id))
}

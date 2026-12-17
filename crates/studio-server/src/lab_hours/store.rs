use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
pub(crate) struct RestrictedRow {
    pub(crate) id: Uuid,
    pub(crate) title: String,
    pub(crate) starts_at: OffsetDateTime,
    pub(crate) ends_at: OffsetDateTime,
    pub(crate) help_off: bool,
}

pub(crate) async fn restricted_lab(
    pool: &PgPool,
    user: Uuid,
    at: OffsetDateTime,
) -> Result<Option<RestrictedRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT r.id, r.title, r.starts_at, r.ends_at, \
                bool_or(e.ai_help::text = 'off') AS help_off \
         FROM planner_reservations r \
         JOIN people_enrolments pe ON pe.cohort_id = r.cohort_id \
         JOIN users u ON lower(u.email) = lower(pe.email) \
         LEFT JOIN labs_assignments a ON a.id = r.assignment_id \
         JOIN labs_experiments e ON e.lab_id = coalesce(r.lab_id, a.lab_id) \
              AND e.lab_version = coalesce(r.lab_version, a.version) \
         WHERE u.id = $1 AND r.kind = 'lab' AND r.state = 'confirmed' \
           AND r.starts_at <= $2 AND r.ends_at > $2 \
           AND e.ai_help::text IN ('hints', 'off') \
         GROUP BY r.id, r.title, r.starts_at, r.ends_at \
         ORDER BY r.ends_at DESC, r.id \
         LIMIT 1",
    )
    .bind(user)
    .bind(at)
    .fetch_optional(pool)
    .await
}

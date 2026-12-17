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
         CROSS JOIN LATERAL (SELECT coalesce(r.lab_id, a.lab_id) AS id) lab \
         CROSS JOIN LATERAL ( \
             SELECT coalesce(r.lab_version, a.version, ( \
                 SELECT max(v.number) FROM labs_versions v \
                 WHERE v.lab_id = lab.id AND v.published_at IS NOT NULL \
             )) AS number \
         ) version \
         JOIN labs_experiments e ON e.lab_id = lab.id AND e.lab_version = version.number \
         WHERE u.id = $1 AND r.kind = 'lab' AND r.state = 'confirmed' \
           AND r.starts_at <= $2 AND r.ends_at > $2 \
           AND e.ai_help::text IN ('hints', 'off') \
           AND NOT EXISTS ( \
               SELECT 1 FROM role_assignments t \
               WHERE t.user_id = u.id AND t.scope = 'batch' AND t.scope_id = r.cohort_id \
                 AND (t.expires_at IS NULL OR t.expires_at > $2) \
           ) \
         GROUP BY r.id, r.title, r.starts_at, r.ends_at \
         ORDER BY r.ends_at DESC, r.id \
         LIMIT 1",
    )
    .bind(user)
    .bind(at)
    .fetch_optional(pool)
    .await
}

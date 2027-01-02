use sqlx::{FromRow, PgExecutor, PgPool};
use studio_db::DbError;
use time::Date;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{AlertId, Rule};
use crate::usage::UsePoint;

pub(crate) struct AlertRow {
    pub(crate) id: AlertId,
    pub(crate) rule: Rule,
    pub(crate) subject: String,
    pub(crate) threshold: f64,
    pub(crate) latest_value: f64,
    pub(crate) peak_value: f64,
    pub(crate) fired_at: OffsetDateTime,
    pub(crate) last_seen_at: OffsetDateTime,
    pub(crate) resolved_at: Option<OffsetDateTime>,
    pub(crate) acknowledged_at: Option<OffsetDateTime>,
}

pub(crate) struct NewAlert<'a> {
    pub(crate) id: AlertId,
    pub(crate) rule: Rule,
    pub(crate) subject: &'a str,
    pub(crate) threshold: f64,
    pub(crate) value: f64,
    pub(crate) at: OffsetDateTime,
}

pub(crate) async fn firing_alerts(executor: impl PgExecutor<'_>) -> Result<Vec<AlertRow>, DbError> {
    Ok(sqlx::query_as!(
        AlertRow,
        r#"SELECT id AS "id: AlertId", rule AS "rule: Rule", subject, threshold, latest_value,
                  peak_value, fired_at, last_seen_at, resolved_at, acknowledged_at
           FROM monitoring_alerts
           WHERE resolved_at IS NULL
           ORDER BY fired_at, subject"#
    )
    .fetch_all(executor)
    .await?)
}

pub(crate) async fn alert_for_update(
    executor: impl PgExecutor<'_>,
    id: AlertId,
) -> Result<Option<AlertRow>, DbError> {
    Ok(sqlx::query_as!(
        AlertRow,
        r#"SELECT id AS "id: AlertId", rule AS "rule: Rule", subject, threshold, latest_value,
                  peak_value, fired_at, last_seen_at, resolved_at, acknowledged_at
           FROM monitoring_alerts
           WHERE id = $1
           FOR UPDATE"#,
        id as AlertId,
    )
    .fetch_optional(executor)
    .await?)
}

pub(crate) async fn insert_alert(
    executor: impl PgExecutor<'_>,
    alert: &NewAlert<'_>,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO monitoring_alerts
             (id, rule, subject, threshold, latest_value, peak_value, fired_at, last_seen_at,
              created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $5, $6, $6, $6, $6)",
        alert.id as AlertId,
        alert.rule as Rule,
        alert.subject,
        alert.threshold,
        alert.value,
        alert.at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn persist_alert(
    executor: impl PgExecutor<'_>,
    id: AlertId,
    value: f64,
    at: OffsetDateTime,
) -> Result<(), DbError> {
    sqlx::query!(
        "UPDATE monitoring_alerts
         SET latest_value = $2, peak_value = GREATEST(peak_value, $2), last_seen_at = $3,
             updated_at = $3
         WHERE id = $1",
        id as AlertId,
        value,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn resolve_alert(
    executor: impl PgExecutor<'_>,
    id: AlertId,
    at: OffsetDateTime,
) -> Result<(), DbError> {
    sqlx::query!(
        "UPDATE monitoring_alerts SET resolved_at = $2, updated_at = $2 WHERE id = $1",
        id as AlertId,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn acknowledge_alert(
    executor: impl PgExecutor<'_>,
    id: AlertId,
    by: Uuid,
    at: OffsetDateTime,
) -> Result<AlertRow, DbError> {
    Ok(sqlx::query_as!(
        AlertRow,
        r#"UPDATE monitoring_alerts
           SET acknowledged_by = COALESCE(acknowledged_by, $2),
               acknowledged_at = COALESCE(acknowledged_at, $3),
               updated_at = $3
           WHERE id = $1
           RETURNING id AS "id: AlertId", rule AS "rule: Rule", subject, threshold, latest_value,
                     peak_value, fired_at, last_seen_at, resolved_at, acknowledged_at"#,
        id as AlertId,
        by,
        at,
    )
    .fetch_one(executor)
    .await?)
}

pub(crate) async fn record_check(
    executor: impl PgExecutor<'_>,
    rule: Rule,
    at: OffsetDateTime,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO monitoring_rule_checks (rule, checked_at, created_at, updated_at)
         VALUES ($1, $2, $2, $2)
         ON CONFLICT (rule) DO UPDATE SET checked_at = $2, updated_at = $2",
        rule as Rule,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn last_check(
    executor: impl PgExecutor<'_>,
) -> Result<Option<OffsetDateTime>, DbError> {
    Ok(
        sqlx::query_scalar!("SELECT max(checked_at) FROM monitoring_rule_checks")
            .fetch_one(executor)
            .await?,
    )
}

const SPANS: &str = concat!(
    "WITH period AS (
        SELECT ($1::date)::timestamp AT TIME ZONE '",
    studio_plugin::studio_time_zone!(),
    "' AS opens,
               least(($2::date + 1)::timestamp AT TIME ZONE '",
    studio_plugin::studio_time_zone!(),
    "', $3) AS closes
    ),
    monitoring_spans AS (
        SELECT s.user_id, s.gpu,
               greatest(s.started_at, p.opens) AS starts,
               least(coalesce(s.ended_at, $3), p.closes) AS ends
        FROM monitoring_gpu_spans s, period p
        WHERE s.started_at < p.closes AND coalesce(s.ended_at, $3) > p.opens
          AND least(coalesce(s.ended_at, $3), p.closes) > greatest(s.started_at, p.opens)
    )"
);

#[derive(FromRow)]
pub(crate) struct UseRow {
    pub(crate) user_id: Uuid,
    pub(crate) name: Option<String>,
    pub(crate) email: Option<String>,
    pub(crate) role: Option<String>,
    pub(crate) batches: Option<String>,
    pub(crate) gpu: String,
    pub(crate) hours: f64,
    pub(crate) sessions: i64,
    pub(crate) last_used_at: OffsetDateTime,
}

pub(crate) async fn usage_rows(
    pool: &PgPool,
    from: Date,
    to: Date,
    now: OffsetDateTime,
) -> Result<Vec<UseRow>, sqlx::Error> {
    let sql = format!(
        "{SPANS}
        SELECT g.user_id, p.display_name AS name, p.email, p.role, p.batches, g.gpu,
               g.hours, g.sessions, g.last_used_at
        FROM (SELECT user_id, gpu,
                     extract(epoch FROM sum(ends - starts))::float8 / 3600 AS hours,
                     count(*) AS sessions, max(ends) AS last_used_at
              FROM monitoring_spans GROUP BY user_id, gpu) g
        LEFT JOIN monitoring_people p ON p.user_id = g.user_id"
    );
    sqlx::query_as::<_, UseRow>(&sql)
        .bind(from)
        .bind(to)
        .bind(now)
        .fetch_all(pool)
        .await
}

pub(crate) async fn usage_series(
    pool: &PgPool,
    from: Date,
    to: Date,
    now: OffsetDateTime,
    bucket: &str,
) -> Result<Vec<UsePoint>, sqlx::Error> {
    let sql = format!(
        concat!("{SPANS},
        monitoring_buckets AS (
            SELECT local::date AS day,
                   local AT TIME ZONE '", studio_plugin::studio_time_zone!(), "' AS opens,
                   (local + ('1 ' || $4)::interval) AT TIME ZONE '", studio_plugin::studio_time_zone!(), "' AS closes
            FROM generate_series(date_trunc($4, $1::date::timestamp), $2::date::timestamp,
                                 ('1 ' || $4)::interval) AS local
        )
        SELECT to_char(b.day, 'YYYY-MM-DD') AS start,
               coalesce(extract(epoch FROM sum(least(s.ends, b.closes) - greatest(s.starts, b.opens))
                                            FILTER (WHERE s.starts IS NOT NULL))::float8 / 3600, 0)
                   AS gpu_hours,
               count(DISTINCT s.user_id) AS people
        FROM monitoring_buckets b
        LEFT JOIN monitoring_spans s ON s.starts < b.closes AND s.ends > b.opens
        GROUP BY b.day ORDER BY b.day"),
        SPANS = SPANS
    );
    sqlx::query_as::<_, UsePoint>(&sql)
        .bind(from)
        .bind(to)
        .bind(now)
        .bind(bucket)
        .fetch_all(pool)
        .await
}

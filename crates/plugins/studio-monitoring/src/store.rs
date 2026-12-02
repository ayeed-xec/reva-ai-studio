use sqlx::PgExecutor;
use studio_db::DbError;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{AlertId, Rule};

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

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;
use sqlx::PgExecutor;
use studio_db::DbError;
use studio_ports::notifier::Attachment;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{ChannelKind, DeliveryId, DeliveryState};

pub(crate) struct PreferencesRow {
    pub channel: ChannelKind,
    pub teams_channel: Option<String>,
    pub quiet_from: Option<i16>,
    pub quiet_until: Option<i16>,
    pub utc_offset_minutes: i16,
}

pub(crate) struct TemplateRow {
    pub topic: String,
    pub subject: String,
    pub body: String,
    pub updated_at: OffsetDateTime,
}

pub(crate) struct NewDelivery<'a> {
    pub id: DeliveryId,
    pub recipient: Uuid,
    pub recipient_name: &'a str,
    pub topic: &'a str,
    pub reference: &'a str,
    pub facts: &'a Value,
    pub channel: ChannelKind,
    pub address: Option<&'a str>,
    pub state: DeliveryState,
    pub last_error: Option<&'a str>,
    pub deliver_after: OffsetDateTime,
    pub now: OffsetDateTime,
}

pub(crate) struct DeliveryRow {
    pub id: DeliveryId,
    pub recipient_name: String,
    pub topic: String,
    pub facts: Value,
    pub channel: ChannelKind,
    pub address: Option<String>,
    pub state: DeliveryState,
    pub attempts: i32,
    pub last_error: Option<String>,
    pub subject: Option<String>,
    pub deliver_after: OffsetDateTime,
    pub delivered_at: Option<OffsetDateTime>,
    pub created_at: OffsetDateTime,
}

pub(crate) struct Settlement<'a> {
    pub state: DeliveryState,
    pub attempts: i32,
    pub subject: Option<&'a str>,
    pub error: Option<&'a str>,
    pub now: OffsetDateTime,
}

pub(crate) async fn preferences(
    executor: impl PgExecutor<'_>,
    user: Uuid,
) -> Result<Option<PreferencesRow>, DbError> {
    Ok(sqlx::query_as!(
        PreferencesRow,
        r#"SELECT channel AS "channel: ChannelKind", teams_channel, quiet_from, quiet_until, utc_offset_minutes
           FROM notifications_preferences WHERE user_id = $1"#,
        user,
    )
    .fetch_optional(executor)
    .await?)
}

pub(crate) async fn save_preferences(
    executor: impl PgExecutor<'_>,
    user: Uuid,
    row: &PreferencesRow,
    now: OffsetDateTime,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO notifications_preferences
             (user_id, channel, teams_channel, quiet_from, quiet_until, utc_offset_minutes, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $7)
         ON CONFLICT (user_id) DO UPDATE SET
             channel = EXCLUDED.channel,
             teams_channel = EXCLUDED.teams_channel,
             quiet_from = EXCLUDED.quiet_from,
             quiet_until = EXCLUDED.quiet_until,
             utc_offset_minutes = EXCLUDED.utc_offset_minutes,
             updated_at = EXCLUDED.updated_at",
        user,
        row.channel as ChannelKind,
        row.teams_channel,
        row.quiet_from,
        row.quiet_until,
        row.utc_offset_minutes,
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn templates(executor: impl PgExecutor<'_>) -> Result<Vec<TemplateRow>, DbError> {
    Ok(sqlx::query_as!(
        TemplateRow,
        "SELECT topic, subject, body, updated_at FROM notifications_templates ORDER BY topic",
    )
    .fetch_all(executor)
    .await?)
}

pub(crate) async fn template(
    executor: impl PgExecutor<'_>,
    topic: &str,
) -> Result<Option<TemplateRow>, DbError> {
    Ok(sqlx::query_as!(
        TemplateRow,
        "SELECT topic, subject, body, updated_at FROM notifications_templates WHERE topic = $1",
        topic,
    )
    .fetch_optional(executor)
    .await?)
}

pub(crate) async fn save_template(
    executor: impl PgExecutor<'_>,
    topic: &str,
    subject: &str,
    body: &str,
    now: OffsetDateTime,
) -> Result<TemplateRow, DbError> {
    Ok(sqlx::query_as!(
        TemplateRow,
        "INSERT INTO notifications_templates (id, topic, subject, body, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $5)
         ON CONFLICT (topic) DO UPDATE SET
             subject = EXCLUDED.subject,
             body = EXCLUDED.body,
             updated_at = EXCLUDED.updated_at
         RETURNING topic, subject, body, updated_at",
        Uuid::now_v7(),
        topic,
        subject,
        body,
        now,
    )
    .fetch_one(executor)
    .await?)
}

pub(crate) async fn insert_delivery(
    executor: impl PgExecutor<'_>,
    delivery: &NewDelivery<'_>,
) -> Result<bool, DbError> {
    let inserted = sqlx::query!(
        "INSERT INTO notifications_deliveries
             (id, recipient_id, recipient_name, topic, reference, facts, channel, address, state,
              last_error, deliver_after, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $12)
         ON CONFLICT (recipient_id, topic, reference) DO NOTHING",
        delivery.id as DeliveryId,
        delivery.recipient,
        delivery.recipient_name,
        delivery.topic,
        delivery.reference,
        delivery.facts,
        delivery.channel as ChannelKind,
        delivery.address,
        delivery.state as DeliveryState,
        delivery.last_error,
        delivery.deliver_after,
        delivery.now,
    )
    .execute(executor)
    .await?;
    Ok(inserted.rows_affected() == 1)
}

pub(crate) async fn delivery(
    executor: impl PgExecutor<'_>,
    id: DeliveryId,
) -> Result<Option<DeliveryRow>, DbError> {
    Ok(sqlx::query_as!(
        DeliveryRow,
        r#"SELECT id AS "id: DeliveryId", recipient_name, topic, facts, channel AS "channel: ChannelKind",
                  address, state AS "state: DeliveryState", attempts, last_error, subject,
                  deliver_after, delivered_at, created_at
           FROM notifications_deliveries WHERE id = $1"#,
        id as DeliveryId,
    )
    .fetch_optional(executor)
    .await?)
}

pub(crate) async fn recent_deliveries(
    executor: impl PgExecutor<'_>,
    limit: i64,
) -> Result<Vec<DeliveryRow>, DbError> {
    Ok(sqlx::query_as!(
        DeliveryRow,
        r#"SELECT id AS "id: DeliveryId", recipient_name, topic, facts, channel AS "channel: ChannelKind",
                  address, state AS "state: DeliveryState", attempts, last_error, subject,
                  deliver_after, delivered_at, created_at
           FROM notifications_deliveries ORDER BY created_at DESC, id DESC LIMIT $1"#,
        limit,
    )
    .fetch_all(executor)
    .await?)
}

pub(crate) async fn settle_delivery(
    executor: impl PgExecutor<'_>,
    id: DeliveryId,
    settlement: &Settlement<'_>,
) -> Result<(), DbError> {
    sqlx::query!(
        "UPDATE notifications_deliveries
         SET state = $2,
             attempts = $3,
             subject = COALESCE($4, subject),
             last_error = $5,
             delivered_at = CASE WHEN $2 = 'delivered'::notifications_delivery_state THEN $6::timestamptz END,
             updated_at = $6
         WHERE id = $1",
        id as DeliveryId,
        settlement.state as DeliveryState,
        settlement.attempts,
        settlement.subject,
        settlement.error,
        settlement.now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) struct DueSoonRow {
    pub title: String,
    pub due_at: OffsetDateTime,
}

pub(crate) async fn save_due_soon(
    executor: impl PgExecutor<'_>,
    assignment: Uuid,
    batch: Uuid,
    title: &str,
    due_at: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO notifications_due_soon (assignment_id, batch_id, title, due_at, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $5)
         ON CONFLICT (assignment_id) DO UPDATE SET
             batch_id = EXCLUDED.batch_id,
             title = EXCLUDED.title,
             due_at = EXCLUDED.due_at,
             updated_at = EXCLUDED.updated_at",
        assignment,
        batch,
        title,
        due_at,
        now,
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn due_soon(
    executor: impl PgExecutor<'_>,
    assignment: Uuid,
) -> Result<Option<DueSoonRow>, DbError> {
    Ok(sqlx::query_as!(
        DueSoonRow,
        "SELECT title, due_at FROM notifications_due_soon WHERE assignment_id = $1",
        assignment,
    )
    .fetch_optional(executor)
    .await?)
}

pub(crate) struct Kept<'a> {
    pub user: Uuid,
    pub delivery: Option<DeliveryId>,
    pub topic: &'a str,
    pub subject: &'a str,
    pub body: &'a str,
    pub reason: Option<&'a str>,
    pub now: OffsetDateTime,
}

#[derive(sqlx::FromRow, serde::Serialize)]
pub(crate) struct Message {
    id: Uuid,
    topic: String,
    subject: String,
    body: String,
    reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub(crate) read_at: Option<OffsetDateTime>,
}

pub(crate) async fn keep(
    executor: impl PgExecutor<'_>,
    kept: &Kept<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO notifications_inbox (id, user_id, delivery_id, topic, subject, body, reason, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .bind(kept.user)
    .bind(kept.delivery.map(DeliveryId::as_uuid))
    .bind(kept.topic)
    .bind(kept.subject)
    .bind(kept.body)
    .bind(kept.reason)
    .bind(kept.now)
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn recipient_of(
    executor: impl PgExecutor<'_>,
    delivery: DeliveryId,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT recipient_id FROM notifications_deliveries WHERE id = $1")
        .bind(delivery.as_uuid())
        .fetch_optional(executor)
        .await
}

pub(crate) async fn attach(
    executor: impl PgExecutor<'_>,
    delivery: DeliveryId,
    files: &Value,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE notifications_deliveries SET attachments = $2 WHERE id = $1")
        .bind(delivery.as_uuid())
        .bind(files)
        .execute(executor)
        .await?;
    Ok(())
}

pub(crate) async fn attachments(
    executor: impl PgExecutor<'_>,
    delivery: DeliveryId,
) -> Result<Vec<Attachment>, sqlx::Error> {
    let stored: Option<Value> =
        sqlx::query_scalar("SELECT attachments FROM notifications_deliveries WHERE id = $1")
            .bind(delivery.as_uuid())
            .fetch_optional(executor)
            .await?
            .flatten();
    Ok(stored
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|file| {
            Some(Attachment {
                file_name: file["file_name"].as_str()?.to_owned(),
                content_type: file["content_type"].as_str()?.to_owned(),
                bytes: STANDARD.decode(file["bytes"].as_str()?).ok()?,
            })
        })
        .collect())
}

pub(crate) async fn inbox(
    executor: impl PgExecutor<'_>,
    user: Uuid,
    limit: i64,
) -> Result<Vec<Message>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, topic, subject, body, reason, created_at, read_at FROM notifications_inbox
         WHERE user_id = $1 ORDER BY created_at DESC, id DESC LIMIT $2",
    )
    .bind(user)
    .bind(limit)
    .fetch_all(executor)
    .await
}

pub(crate) async fn mark_read(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    user: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE notifications_inbox SET read_at = COALESCE(read_at, $3) WHERE id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(user)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}

pub(crate) async fn clear_attachments(
    executor: impl PgExecutor<'_>,
    delivery: DeliveryId,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE notifications_deliveries SET attachments = NULL WHERE id = $1")
        .bind(delivery.as_uuid())
        .execute(executor)
        .await?;
    Ok(())
}

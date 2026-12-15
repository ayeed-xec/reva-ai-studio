use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgExecutor};
use studio_plugin::events::AttachedFile;
use studio_plugin::{Caller, PluginState};
use studio_ports::notifier::Attachment;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::DeliveryId;
use crate::error::NotificationsError;
use crate::http::Delivery;

const INBOX_LENGTH: i64 = 100;

pub(crate) struct Kept<'a> {
    pub user: Uuid,
    pub delivery: Option<DeliveryId>,
    pub topic: &'a str,
    pub subject: &'a str,
    pub body: &'a str,
    pub reason: Option<&'a str>,
    pub now: OffsetDateTime,
}

#[derive(FromRow, Serialize)]
pub(crate) struct Message {
    id: Uuid,
    topic: String,
    subject: String,
    body: String,
    reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    read_at: Option<OffsetDateTime>,
}

#[derive(Serialize)]
pub(crate) struct Inbox {
    messages: Vec<Message>,
    unread: usize,
    email_ready: bool,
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

pub(crate) fn encode_files(files: &[AttachedFile]) -> Value {
    Value::Array(
        files
            .iter()
            .map(|file| {
                json!({
                    "file_name": file.file_name,
                    "content_type": file.content_type,
                    "bytes": STANDARD.encode(&file.bytes),
                })
            })
            .collect(),
    )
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

pub(crate) async fn list(
    State(state): State<PluginState>,
    Extension(delivery): Extension<Delivery>,
    caller: Caller,
) -> Result<Json<Inbox>, NotificationsError> {
    let messages: Vec<Message> = sqlx::query_as(
        "SELECT id, topic, subject, body, reason, created_at, read_at FROM notifications_inbox
         WHERE user_id = $1 ORDER BY created_at DESC, id DESC LIMIT $2",
    )
    .bind(caller.user().as_uuid())
    .bind(INBOX_LENGTH)
    .fetch_all(state.db.pool())
    .await?;
    let unread = messages
        .iter()
        .filter(|message| message.read_at.is_none())
        .count();
    Ok(Json(Inbox {
        messages,
        unread,
        email_ready: delivery.mail_ready,
    }))
}

pub(crate) async fn mark_read(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, NotificationsError> {
    sqlx::query(
        "UPDATE notifications_inbox SET read_at = COALESCE(read_at, $3) WHERE id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(caller.user().as_uuid())
    .bind(state.clock.now())
    .execute(state.db.pool())
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

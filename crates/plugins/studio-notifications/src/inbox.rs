use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;
use serde_json::{Value, json};
use studio_plugin::events::AttachedFile;
use studio_plugin::{Caller, PluginState};
use uuid::Uuid;

use crate::error::NotificationsError;
use crate::http::Delivery;
use crate::store::{self, Message};

const INBOX_LENGTH: i64 = 100;

#[derive(Serialize)]
pub(crate) struct Inbox {
    messages: Vec<Message>,
    unread: usize,
    email_ready: bool,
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

pub(crate) async fn list(
    State(state): State<PluginState>,
    Extension(delivery): Extension<Delivery>,
    caller: Caller,
) -> Result<Json<Inbox>, NotificationsError> {
    let messages = store::inbox(state.db.pool(), caller.user().as_uuid(), INBOX_LENGTH).await?;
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
    store::mark_read(
        state.db.pool(),
        id,
        caller.user().as_uuid(),
        state.clock.now(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

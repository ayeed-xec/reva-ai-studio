use std::fmt::Write as _;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem};
use studio_ports::blobs::{BlobKey, BlobStore};
use time::Duration;
use uuid::Uuid;

use crate::store;
use studio_documents::{self as extract, Extracted, Kind, Refusal};

pub(crate) const MAX_PER_MESSAGE: usize = 5;
pub(crate) const MAX_PER_CONVERSATION: usize = 10;
pub(crate) const MAX_ATTACHED_CHARS: usize = 48_000;
const KEPT_FOR: Duration = Duration::hours(24);
const MAX_NAME_CHARS: usize = 120;

pub(crate) type Blobs = Arc<dyn BlobStore>;

#[derive(Deserialize)]
pub(crate) struct Upload {
    name: String,
}

#[derive(Serialize)]
pub(crate) struct Attachment {
    id: Uuid,
    name: String,
    kind: &'static str,
    notes: Vec<String>,
    images: usize,
    characters: usize,
}

pub(crate) struct Loaded {
    pub(crate) text: String,
    pub(crate) images: Vec<String>,
}

pub(crate) async fn upload(
    State(state): State<PluginState>,
    Extension(blobs): Extension<Blobs>,
    caller: Caller,
    Query(upload): Query<Upload>,
    body: Bytes,
) -> Result<Json<Attachment>, Problem> {
    let name = clean_name(&upload.name);
    let bytes = body.to_vec();
    let kind = extract::sniff(&bytes).map_err(|refusal| refused(&refusal))?;
    let (bytes, extracted) = read(kind, bytes).await?;
    let id = Uuid::now_v7();
    let key = blob_key(caller.user().as_uuid(), id)?;
    let size = bytes.len();
    blobs.put(&key, bytes).await.map_err(|_| unavailable())?;
    let now = state.clock.now();
    store::add_attachment(
        state.db.pool(),
        store::NewAttachment {
            id,
            user: caller.user().as_uuid(),
            name: &name,
            kind: kind.key(),
            size: i64::try_from(size).unwrap_or(i64::MAX),
            blob_key: key.as_str(),
            at: now,
        },
    )
    .await
    .map_err(|_| unavailable())?;
    sweep(&state, &blobs, now - KEPT_FOR).await;
    Ok(Json(Attachment {
        id,
        name,
        kind: kind.key(),
        notes: extracted.notes,
        images: extracted.images.len(),
        characters: extracted.text.chars().count(),
    }))
}

pub(crate) async fn load(
    state: &PluginState,
    blobs: &Blobs,
    caller: &Caller,
    ids: &[Uuid],
    vision: bool,
) -> Result<Vec<Loaded>, Problem> {
    let rows = store::attachments(
        state.db.pool(),
        caller.user().as_uuid(),
        ids,
        state.clock.now() - KEPT_FOR,
    )
    .await
    .map_err(|_| unavailable())?;
    let mut loaded = Vec::with_capacity(ids.len());
    for id in ids {
        let row = rows.iter().find(|row| row.id == *id).ok_or_else(|| {
            Problem::new(
                StatusCode::GONE,
                "attachment_expired",
                "An attached file is no longer kept (files are kept for 24 hours). Attach it again.",
            )
        })?;
        let kind = Kind::parse(&row.kind).ok_or_else(unavailable)?;
        let key = BlobKey::new(row.blob_key.clone()).map_err(|_| unavailable())?;
        let bytes = blobs.get(&key).await.map_err(|_| unavailable())?;
        let (_, extracted) = read(kind, bytes).await?;
        let mut text = extract::describe(kind, &row.name, &extracted);
        let images = if vision {
            extracted
                .images
                .iter()
                .map(extract::Image::data_url)
                .collect()
        } else {
            if !extracted.images.is_empty() {
                let _ = write!(
                    text,
                    "\n\n({} image(s) from this file were not sent: the chosen model cannot read images.)",
                    extracted.images.len()
                );
            }
            Vec::new()
        };
        loaded.push(Loaded { text, images });
    }
    Ok(loaded)
}

async fn read(kind: Kind, bytes: Vec<u8>) -> Result<(Vec<u8>, Extracted), Problem> {
    tokio::task::spawn_blocking(move || {
        let extracted = extract::extract(kind, &bytes);
        extracted.map(|extracted| (bytes, extracted))
    })
    .await
    .map_err(|_| refused(&Refusal::Malformed("the file broke the reader".to_owned())))?
    .map_err(|refusal| refused(&refusal))
}

async fn sweep(state: &PluginState, blobs: &Blobs, before: time::OffsetDateTime) {
    match store::expire_attachments(state.db.pool(), before).await {
        Ok(keys) => {
            for key in keys {
                if let Ok(key) = BlobKey::new(key)
                    && let Err(error) = blobs.delete(&key).await
                {
                    tracing::warn!(%error, "an expired chat attachment could not be deleted");
                }
            }
        }
        Err(error) => tracing::warn!(%error, "expired chat attachments could not be listed"),
    }
}

fn blob_key(user: Uuid, id: Uuid) -> Result<BlobKey, Problem> {
    BlobKey::new(format!("chat/attachments/{user}/{id}")).map_err(|_| unavailable())
}

fn clean_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|character| !character.is_control() && *character != '"')
        .take(MAX_NAME_CHARS)
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        "attachment".to_owned()
    } else {
        cleaned.to_owned()
    }
}

fn refused(refusal: &Refusal) -> Problem {
    let (status, code) = match refusal {
        Refusal::TooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "attachment_too_large"),
        Refusal::Unsupported => (StatusCode::UNSUPPORTED_MEDIA_TYPE, "attachment_unsupported"),
        Refusal::Encrypted => (StatusCode::UNPROCESSABLE_ENTITY, "attachment_encrypted"),
        Refusal::Unsafe(_) => (StatusCode::UNPROCESSABLE_ENTITY, "attachment_unsafe"),
        Refusal::Malformed(_) => (StatusCode::UNPROCESSABLE_ENTITY, "attachment_unreadable"),
    };
    Problem::new(status, code, refusal.message())
}

fn unavailable() -> Problem {
    Problem::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "attachments_unavailable",
        "Attached files could not be stored or read right now. Try again in a minute.",
    )
}

#[cfg(test)]
mod tests {
    use super::clean_name;

    #[test]
    fn names_lose_control_characters_and_quotes() {
        assert_eq!(clean_name("lab\n\"report\".pdf"), "labreport.pdf");
        assert_eq!(clean_name("  \u{7}  "), "attachment");
        assert_eq!(clean_name(&"a".repeat(500)).len(), 120);
    }
}

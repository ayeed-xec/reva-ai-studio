use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{Audience, EngineState, ModelState, RequestState, Source};
use crate::files::check::Check;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileDraft {
    pub(crate) path: String,
    pub(crate) bytes: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NewModel {
    pub(crate) name: String,
    pub(crate) source: Source,
    #[serde(default)]
    pub(crate) repository: Option<String>,
    #[serde(default)]
    pub(crate) revision: Option<String>,
    #[serde(default)]
    pub(crate) files: Vec<FileDraft>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TokenDraft {
    pub(crate) token: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct OffsetQuery {
    pub(crate) offset: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EngineDraft {
    pub(crate) booking: Uuid,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RequestDraft {
    pub(crate) name: String,
    pub(crate) source: String,
    pub(crate) licence: String,
    pub(crate) audience: Audience,
    pub(crate) reason: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NoteDraft {
    #[serde(default)]
    pub(crate) note: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct Created {
    pub(crate) id: Uuid,
}

#[derive(Debug, Serialize)]
pub(crate) struct FileReceived {
    pub(crate) received: u64,
}

#[derive(Debug, Serialize)]
pub(crate) struct Storage {
    pub(crate) used: u64,
    pub(crate) quota: u64,
    pub(crate) largest: u64,
}

#[derive(Debug, Serialize)]
pub(crate) struct BookingView {
    pub(crate) id: Uuid,
    pub(crate) slice: String,
    pub(crate) memory_gib: u32,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) ends_at: OffsetDateTime,
}

#[derive(Debug, Serialize)]
pub(crate) struct ModelSummary {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) served_name: String,
    pub(crate) source: Source,
    pub(crate) repository: Option<String>,
    pub(crate) state: ModelState,
    pub(crate) problem: Option<String>,
    pub(crate) bytes: u64,
    pub(crate) gpu_gib: Option<u32>,
    pub(crate) engine: Option<EngineView>,
    pub(crate) request: Option<RequestView>,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) created_at: OffsetDateTime,
}

#[derive(Debug, Serialize)]
pub(crate) struct ModelList {
    pub(crate) models: Vec<ModelSummary>,
    pub(crate) storage: Storage,
    pub(crate) has_token: bool,
    pub(crate) bookings: Vec<BookingView>,
    pub(crate) student_publishing: bool,
    pub(crate) endpoint: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct FileView {
    pub(crate) path: String,
    pub(crate) bytes: u64,
    pub(crate) received: u64,
}

#[derive(Debug, Serialize)]
pub(crate) struct EventView {
    pub(crate) action: String,
    pub(crate) detail: String,
    pub(crate) by_owner: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) at: OffsetDateTime,
}

#[derive(Debug, Serialize)]
pub(crate) struct ModelDetail {
    #[serde(flatten)]
    pub(crate) summary: ModelSummary,
    pub(crate) revision: Option<String>,
    pub(crate) architecture: Option<String>,
    pub(crate) checks: Vec<Check>,
    pub(crate) files: Vec<FileView>,
    pub(crate) requests: Vec<RequestView>,
    pub(crate) events: Vec<EventView>,
}

#[derive(Debug, Serialize)]
pub(crate) struct EngineView {
    pub(crate) id: Uuid,
    pub(crate) model_id: Uuid,
    pub(crate) booking_id: Uuid,
    pub(crate) slice: String,
    pub(crate) state: EngineState,
    pub(crate) problem: Option<String>,
    pub(crate) served_name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) started_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) ends_at: OffsetDateTime,
}

#[derive(Debug, Serialize)]
pub(crate) struct ServePlan {
    pub(crate) tier: String,
    pub(crate) model_url: String,
    pub(crate) served_name: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct RequestView {
    pub(crate) id: Uuid,
    pub(crate) model_id: Uuid,
    pub(crate) owner_id: Uuid,
    pub(crate) name: String,
    pub(crate) served_name: String,
    pub(crate) source: String,
    pub(crate) licence: String,
    pub(crate) audience: Audience,
    pub(crate) reason: String,
    pub(crate) state: RequestState,
    pub(crate) tier: String,
    pub(crate) note: Option<String>,
    pub(crate) problem: Option<String>,
    pub(crate) serve: Option<ServePlan>,
    pub(crate) tier_gpu_gib: Option<u32>,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub(crate) decided_at: Option<OffsetDateTime>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ReviewItem {
    #[serde(flatten)]
    pub(crate) request: RequestView,
    pub(crate) person: String,
    pub(crate) bytes: u64,
    pub(crate) architecture: Option<String>,
    pub(crate) gpu_gib: Option<u32>,
    pub(crate) embedding: bool,
    pub(crate) repository: Option<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ReviewList {
    pub(crate) requests: Vec<ReviewItem>,
}

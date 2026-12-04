use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::Kind;
use crate::sync::SyncStatus;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NewDataset {
    pub(crate) upload_id: Uuid,
    #[serde(flatten)]
    pub(crate) details: DetailsDraft,
}

#[derive(Deserialize)]
pub(crate) struct DetailsDraft {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) description: String,
    #[serde(default)]
    pub(crate) source: String,
    #[serde(default)]
    pub(crate) licence: Option<String>,
    pub(crate) kind: Kind,
    #[serde(default)]
    pub(crate) personal_data: bool,
    #[serde(default)]
    pub(crate) batch_ids: Vec<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NewVersion {
    pub(crate) upload_id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReasonDraft {
    pub(crate) reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StorageDraft {
    pub(crate) gib: u32,
    pub(crate) reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DecisionDraft {
    #[serde(default)]
    pub(crate) gib: Option<u32>,
    #[serde(default)]
    pub(crate) note: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ImportDraft {
    pub(crate) item_id: String,
    #[serde(default)]
    pub(crate) dataset_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub(crate) struct PreviewQuery {
    #[serde(default)]
    pub(crate) version: Option<u32>,
}

#[derive(Deserialize)]
pub(crate) struct FolderQuery {
    #[serde(default)]
    pub(crate) folder: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct CallbackQuery {
    #[serde(default)]
    pub(crate) code: Option<String>,
    #[serde(default)]
    pub(crate) state: Option<String>,
    #[serde(default)]
    pub(crate) error: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct BatchView {
    pub(crate) id: Uuid,
    pub(crate) name: String,
}

#[derive(Serialize)]
pub(crate) struct YourRights {
    pub(crate) mine: bool,
    pub(crate) can_hide: bool,
}

#[derive(Serialize)]
pub(crate) struct DatasetView {
    pub(crate) id: Uuid,
    pub(crate) slug: String,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) source: String,
    pub(crate) licence: Option<String>,
    pub(crate) kind: Kind,
    pub(crate) personal_data: bool,
    pub(crate) owner: String,
    pub(crate) you: YourRights,
    pub(crate) hidden: bool,
    pub(crate) hidden_reason: Option<String>,
    pub(crate) version: Option<u32>,
    pub(crate) bytes: u64,
    pub(crate) files: u32,
    pub(crate) format: Option<String>,
    pub(crate) in_notebook: bool,
    pub(crate) notebook_path: String,
    pub(crate) aidaptiv: AidaptivChoice,
    pub(crate) batches: Vec<BatchView>,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) updated_at: OffsetDateTime,
}

#[derive(Serialize)]
pub(crate) struct AidaptivChoice {
    pub(crate) marked: bool,
    pub(crate) can_mark: bool,
}

#[derive(Serialize)]
pub(crate) struct DatasetList {
    pub(crate) datasets: Vec<DatasetView>,
    pub(crate) storage: Storage,
}

#[derive(Serialize)]
pub(crate) struct VersionView {
    pub(crate) version: u32,
    pub(crate) bytes: u64,
    pub(crate) files: u32,
    pub(crate) format: String,
    pub(crate) origin: String,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) created_at: OffsetDateTime,
    pub(crate) gpu: Option<SyncView>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct SyncView {
    pub(crate) status: SyncStatus,
    pub(crate) words: String,
    pub(crate) reason: Option<String>,
    pub(crate) path: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct HistoryView {
    pub(crate) action: String,
    pub(crate) reason: String,
    pub(crate) by: String,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) at: OffsetDateTime,
}

#[derive(Serialize)]
pub(crate) struct DatasetDetail {
    pub(crate) dataset: DatasetView,
    pub(crate) versions: Vec<VersionView>,
    pub(crate) history: Vec<HistoryView>,
    pub(crate) gpu: Option<SyncView>,
    pub(crate) aidaptiv: Option<SyncView>,
    pub(crate) can_retry_sync: bool,
}

#[derive(Serialize)]
pub(crate) struct RequestView {
    pub(crate) id: Uuid,
    pub(crate) person: String,
    pub(crate) requested_gib: u32,
    pub(crate) reason: String,
    pub(crate) status: String,
    pub(crate) granted_gib: Option<u32>,
    pub(crate) note: Option<String>,
    pub(crate) used_bytes: u64,
    pub(crate) limit_bytes: u64,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub(crate) decided_at: Option<OffsetDateTime>,
}

#[derive(Serialize)]
pub(crate) struct Storage {
    pub(crate) used_bytes: u64,
    pub(crate) limit_bytes: u64,
    pub(crate) base_gib: u32,
    pub(crate) extra_gib: u32,
    pub(crate) max_file_bytes: u64,
    pub(crate) requests: Vec<RequestView>,
}

#[derive(Serialize)]
pub(crate) struct RequestList {
    pub(crate) requests: Vec<RequestView>,
}

#[derive(Serialize)]
pub(crate) struct PersonUsageView {
    pub(crate) person_id: Uuid,
    pub(crate) name: String,
    pub(crate) used_bytes: u64,
    pub(crate) limit_bytes: u64,
    pub(crate) datasets: u32,
}

#[derive(Serialize)]
pub(crate) struct UsageList {
    pub(crate) people: Vec<PersonUsageView>,
    pub(crate) total_bytes: u64,
}

#[derive(Serialize)]
pub(crate) struct Created {
    pub(crate) id: Uuid,
    pub(crate) slug: String,
}

#[derive(Serialize)]
pub(crate) struct VersionAdded {
    pub(crate) version: u32,
}

#[derive(Serialize)]
pub(crate) struct UploadStarted {
    pub(crate) id: Uuid,
    pub(crate) left_bytes: u64,
    pub(crate) max_file_bytes: u64,
}

#[derive(Serialize)]
pub(crate) struct FileReceived {
    pub(crate) bytes: u64,
}

#[derive(Serialize)]
pub(crate) struct RequestCreated {
    pub(crate) id: Uuid,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DriveState {
    Off,
    NeedsMicrosoftSignIn,
    NotConnected,
    Connected,
}

#[derive(Serialize)]
pub(crate) struct OneDriveStatus {
    pub(crate) state: DriveState,
    pub(crate) drive_owner: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub(crate) connected_at: Option<OffsetDateTime>,
}

#[derive(Serialize)]
pub(crate) struct ConnectStarted {
    pub(crate) open: String,
}

#[derive(Serialize)]
pub(crate) struct DriveItemView {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) folder: bool,
    pub(crate) bytes: u64,
    pub(crate) children: u64,
}

#[derive(Serialize)]
pub(crate) struct DriveList {
    pub(crate) items: Vec<DriveItemView>,
}

#[derive(Serialize)]
pub(crate) struct ImportView {
    pub(crate) id: Uuid,
    pub(crate) item_name: String,
    pub(crate) status: String,
    pub(crate) message: Option<String>,
    pub(crate) dataset_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) created_at: OffsetDateTime,
}

#[derive(Serialize)]
pub(crate) struct ImportList {
    pub(crate) imports: Vec<ImportView>,
}

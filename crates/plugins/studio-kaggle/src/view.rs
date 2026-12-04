use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AccountState {
    NotConnected,
    Connected,
}

#[derive(Serialize)]
pub(crate) struct AccountView {
    pub(crate) state: AccountState,
    pub(crate) username: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub(crate) connected_at: Option<OffsetDateTime>,
    pub(crate) import_on: bool,
    pub(crate) gpu_runs: bool,
}

#[derive(Deserialize)]
pub(crate) struct ConnectDraft {
    pub(crate) username: String,
    pub(crate) key: String,
}

#[derive(Deserialize)]
pub(crate) struct SearchQuery {
    #[serde(default)]
    pub(crate) search: String,
    #[serde(default)]
    pub(crate) page: Option<u32>,
}

#[derive(Serialize)]
pub(crate) struct DatasetResult {
    pub(crate) reference: String,
    pub(crate) title: String,
    pub(crate) subtitle: Option<String>,
    pub(crate) bytes: Option<u64>,
    pub(crate) licence: Option<String>,
    pub(crate) url: String,
    pub(crate) updated: Option<String>,
    pub(crate) downloads: Option<u64>,
    pub(crate) fits: bool,
}

#[derive(Serialize)]
pub(crate) struct SearchList {
    pub(crate) datasets: Vec<DatasetResult>,
    pub(crate) left_bytes: u64,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
pub(crate) struct ImportDraft {
    pub(crate) reference: String,
    #[serde(default = "yes")]
    pub(crate) add_to_notebook: bool,
}

#[derive(Serialize)]
pub(crate) struct ImportView {
    pub(crate) id: Uuid,
    pub(crate) reference: String,
    pub(crate) title: String,
    pub(crate) licence: Option<String>,
    pub(crate) bytes: u64,
    pub(crate) received_bytes: u64,
    pub(crate) status: String,
    pub(crate) message: Option<String>,
    pub(crate) dataset_id: Option<Uuid>,
    pub(crate) notebook_path: Option<String>,
    pub(crate) url: String,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) created_at: OffsetDateTime,
}

#[derive(Serialize)]
pub(crate) struct ImportList {
    pub(crate) imports: Vec<ImportView>,
}

#[derive(Deserialize)]
pub(crate) struct RunDraft {
    pub(crate) lab_id: Uuid,
    #[serde(default)]
    pub(crate) notebook: Option<String>,
    #[serde(default)]
    pub(crate) sources: Vec<Uuid>,
    #[serde(default = "yes")]
    pub(crate) gpu: bool,
    #[serde(default)]
    pub(crate) internet: bool,
    #[serde(default)]
    pub(crate) understood: bool,
}

#[derive(Deserialize)]
pub(crate) struct RunsQuery {
    #[serde(default)]
    pub(crate) lab: Option<Uuid>,
}

#[derive(Serialize)]
pub(crate) struct OutputView {
    pub(crate) status: String,
    pub(crate) message: Option<String>,
    pub(crate) files: u32,
    pub(crate) bytes: u64,
    pub(crate) folder: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct RunView {
    pub(crate) id: Uuid,
    pub(crate) lab_id: Uuid,
    pub(crate) lab_title: String,
    pub(crate) kernel: String,
    pub(crate) url: String,
    pub(crate) version: Option<i32>,
    pub(crate) sources: Vec<String>,
    pub(crate) gpu: bool,
    pub(crate) internet: bool,
    pub(crate) status: String,
    pub(crate) failure: Option<String>,
    pub(crate) finished: bool,
    pub(crate) output: OutputView,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) created_at: OffsetDateTime,
}

#[derive(Serialize)]
pub(crate) struct RunList {
    pub(crate) runs: Vec<RunView>,
}

#[derive(Serialize)]
pub(crate) struct OutputFileView {
    pub(crate) path: String,
    pub(crate) bytes: u64,
}

#[derive(Serialize)]
pub(crate) struct OutputList {
    pub(crate) folder: String,
    pub(crate) files: Vec<OutputFileView>,
}

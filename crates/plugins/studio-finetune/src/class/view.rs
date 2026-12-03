use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::class::store::DatasetSummary;

#[derive(Serialize)]
pub(crate) struct ClassOptions {
    pub(crate) models: Vec<ClassModel>,
    pub(crate) datasets: Vec<DatasetSummary>,
    pub(crate) library: Vec<LibraryDataset>,
    pub(crate) defaults: ClassRecipe,
    pub(crate) lora_ranks: [u32; 2],
    pub(crate) seq_lens: [u32; 3],
    pub(crate) max_micro_batch: u32,
    pub(crate) max_epochs: u32,
    pub(crate) budget_mib: u32,
    pub(crate) slice_memory_gib: u32,
    pub(crate) runs_per_share: u32,
    pub(crate) gpu_shares: u16,
    pub(crate) run_minutes: u32,
    pub(crate) daily_minutes: u32,
    pub(crate) minutes_left: u32,
    pub(crate) dataset_max_kib: usize,
    pub(crate) lab_windows: Vec<LabWindowView>,
    pub(crate) queue: ClassQueue,
}

#[derive(Serialize)]
pub(crate) struct ClassModel {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) parameters_millions: u32,
    pub(crate) needs_mib: u32,
}

#[derive(Clone, Copy, Serialize)]
pub(crate) struct ClassRecipe {
    pub(crate) lora_rank: u32,
    pub(crate) micro_batch: u32,
    pub(crate) seq_len: u32,
    pub(crate) epochs: u32,
}

#[derive(Serialize)]
pub(crate) struct ClassQueue {
    pub(crate) waiting: usize,
    pub(crate) training: usize,
}

#[derive(Serialize)]
pub(crate) struct LabWindowView {
    pub(crate) id: Uuid,
    pub(crate) batch_id: Uuid,
    pub(crate) batch: String,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) ends_at: OffsetDateTime,
}

#[derive(Serialize)]
pub(crate) struct LabWindowList {
    pub(crate) windows: Vec<LabWindowView>,
}

#[derive(Serialize)]
pub(crate) struct DatasetList {
    pub(crate) datasets: Vec<DatasetSummary>,
    pub(crate) library: Vec<LibraryDataset>,
}

#[derive(Serialize)]
pub(crate) struct LibraryDataset {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) version: u32,
    pub(crate) bytes: u64,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) created_at: OffsetDateTime,
}

#[derive(Serialize)]
pub(crate) struct Created {
    pub(crate) id: Uuid,
}

use std::collections::HashMap;

use serde::Serialize;
use studio_plugin::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::config::Settings;
use crate::domain::{self, JobState};
use crate::spec::JobId;
use crate::store::{JobRow, WindowRow};

#[derive(Serialize)]
pub(crate) struct Board {
    jobs: Vec<JobView>,
    windows: Vec<WindowRow>,
    images: Vec<String>,
    pool_shares: u32,
    max_run_hours: u32,
    checkpoint_base: String,
    free_shares: Option<u32>,
    cluster_reachable: bool,
}

#[derive(Serialize)]
pub(crate) struct JobView {
    id: JobId,
    name: String,
    image: String,
    command: Vec<String>,
    gpu_shares: i32,
    max_run_hours: i32,
    checkpoint_dir: String,
    attempt: i32,
    state: JobState,
    outcome: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    queued_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    started_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    finished_at: Option<OffsetDateTime>,
    position: Option<i64>,
    waiting_reason: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct WindowDecisionRow {
    requester: String,
    #[serde(flatten)]
    window: WindowRow,
}

#[derive(Serialize)]
pub(crate) struct Created<T: Serialize> {
    pub(crate) id: T,
}

impl Board {
    pub(crate) fn new(
        settings: &Settings,
        owner: UserId,
        jobs: Vec<JobView>,
        windows: Vec<WindowRow>,
        free_shares: Option<u32>,
        cluster_reachable: bool,
    ) -> Self {
        Self {
            jobs,
            windows,
            images: settings.images.iter().map(ToString::to_string).collect(),
            pool_shares: settings.pool_shares.get(),
            max_run_hours: settings.max_run_hours.get(),
            checkpoint_base: format!("{}/{}/", settings.checkpoint_root, owner.as_uuid()),
            free_shares,
            cluster_reachable,
        }
    }
}

impl JobView {
    pub(crate) fn new(row: JobRow, free_shares: Option<u32>) -> Self {
        let waiting = row.state == JobState::Waiting;
        let ahead = row.ahead.unwrap_or_default();
        Self {
            position: waiting.then(|| ahead.saturating_add(1)),
            waiting_reason: waiting.then(|| {
                domain::why_waiting(ahead, row.gpu_shares, free_shares, row.started_at.is_some())
            }),
            id: row.id,
            name: row.name,
            image: row.image,
            command: row.command,
            gpu_shares: row.gpu_shares,
            max_run_hours: row.max_run_hours,
            checkpoint_dir: row.checkpoint_dir,
            attempt: row.attempt,
            state: row.state,
            outcome: row.outcome,
            queued_at: row.queued_at,
            started_at: row.started_at,
            finished_at: row.finished_at,
        }
    }
}

impl WindowDecisionRow {
    pub(crate) fn new(names: &HashMap<Uuid, String>, window: WindowRow) -> Self {
        Self {
            requester: names
                .get(&window.requester_id)
                .cloned()
                .unwrap_or_else(|| "A researcher".to_owned()),
            window,
        }
    }
}

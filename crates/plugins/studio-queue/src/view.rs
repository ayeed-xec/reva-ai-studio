use std::collections::HashMap;

use serde::Serialize;
use studio_plugin::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::config::Settings;
use crate::domain::{self, JobState, PoolUse};
use crate::spec::JobId;
use crate::store::{JobRow, WaitingRow, WindowRow};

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
    datasets: Vec<String>,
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
pub(crate) struct WaitingList {
    free_shares: Option<u32>,
    booked_shares: Option<u32>,
    jobs: Vec<WaitingJob>,
}

#[derive(Serialize)]
pub(crate) struct WaitingJob {
    id: JobId,
    name: String,
    researcher: String,
    gpu_shares: i32,
    #[serde(with = "time::serde::rfc3339")]
    queued_at: OffsetDateTime,
    position: i64,
    reason: String,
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
    pub(crate) fn new(row: JobRow, pool: Option<PoolUse>) -> Self {
        let waiting = row.state == JobState::Waiting;
        let ahead = row.ahead.unwrap_or_default();
        Self {
            position: waiting.then(|| ahead.saturating_add(1)),
            waiting_reason: waiting.then(|| {
                domain::why_waiting(
                    ahead,
                    row.gpu_shares,
                    pool,
                    row.started_at.is_some(),
                    row.admitted,
                )
            }),
            id: row.id,
            name: row.name,
            image: row.image,
            command: row.command,
            gpu_shares: row.gpu_shares,
            max_run_hours: row.max_run_hours,
            checkpoint_dir: row.checkpoint_dir,
            datasets: row.datasets,
            attempt: row.attempt,
            state: row.state,
            outcome: row.outcome,
            queued_at: row.queued_at,
            started_at: row.started_at,
            finished_at: row.finished_at,
        }
    }
}

impl WaitingList {
    pub(crate) fn new(
        names: &HashMap<Uuid, String>,
        rows: Vec<WaitingRow>,
        pool: Option<PoolUse>,
    ) -> Self {
        Self {
            free_shares: pool.map(|pool| pool.free),
            booked_shares: pool.map(|pool| pool.booked),
            jobs: rows
                .into_iter()
                .map(|row| {
                    let ahead = row.ahead.unwrap_or_default();
                    WaitingJob {
                        reason: domain::why_waiting(
                            ahead,
                            row.gpu_shares,
                            pool,
                            row.started_at.is_some(),
                            row.admitted,
                        ),
                        position: ahead.saturating_add(1),
                        researcher: researcher(names, row.owner_id),
                        id: row.id,
                        name: row.name,
                        gpu_shares: row.gpu_shares,
                        queued_at: row.queued_at,
                    }
                })
                .collect(),
        }
    }
}

impl WindowDecisionRow {
    pub(crate) fn new(names: &HashMap<Uuid, String>, window: WindowRow) -> Self {
        Self {
            requester: researcher(names, window.requester_id),
            window,
        }
    }
}

fn researcher(names: &HashMap<Uuid, String>, id: Uuid) -> String {
    names
        .get(&id)
        .cloned()
        .unwrap_or_else(|| "A researcher".to_owned())
}

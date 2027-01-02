use std::sync::Arc;

use serde::{Deserialize, Serialize};
use studio_compute::provider::ComputeError;
use studio_compute::workload::WorkloadSpec;
use studio_db::jobs::{JobId as RunnerJobId, NewJob};
use studio_plugin::{Job, JobHandler, PluginState, UserId};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{self, Change, JobState, PoolUse};
use crate::error::QueueError;
use crate::service::{self, Experiments, within};
use crate::spec::{self, Experiment};
use crate::store::{self, TrackedJob};

const RETRY_AFTER: time::Duration = time::Duration::MINUTE;
const LEASE: time::Duration = time::Duration::minutes(2);

#[derive(Serialize, Deserialize)]
pub(crate) struct AdmitJobs {}

impl Job for AdmitJobs {
    const KIND: &'static str = "queue.admit_jobs";
}

pub(crate) struct Pass {
    pub(crate) pool: Option<PoolUse>,
    pub(crate) cluster_reachable: bool,
}

pub(crate) fn handler(desk: Arc<Experiments>) -> JobHandler {
    JobHandler::new(move |_: AdmitJobs, state: PluginState| {
        let desk = Arc::clone(&desk);
        async move {
            let db = state.db.pool();
            if store::held_jobs(db).await?.is_empty()
                && store::admitted_live_jobs(db).await?.is_empty()
            {
                return Ok(());
            }
            run(&state, &desk).await.map(drop)
        }
    })
    .every_minute()
}

pub(crate) async fn run(state: &PluginState, desk: &Experiments) -> Result<Pass, QueueError> {
    let db = state.db.pool();
    let now = state.clock.now();
    let mut cluster_reachable = true;
    for job in store::admitted_live_jobs(db).await? {
        cluster_reachable &= service::observe_reporting(state, desk, &job).await?;
    }
    let mut look = look(state, desk).await?;
    look.cluster_reachable &= cluster_reachable;
    let held = store::held_jobs(db).await?;
    if held.is_empty() {
        return Ok(look);
    }
    let holder = Uuid::now_v7();
    if !store::take_admission_lease(db, holder, now, now + LEASE).await? {
        schedule(db, now + RETRY_AFTER).await?;
        return Ok(look);
    }
    let admitted = admit_held(state, desk, holder, &held, &mut look).await;
    store::release_admission_lease(db, holder).await?;
    if admitted? > 0 {
        schedule(db, now + RETRY_AFTER).await?;
    }
    Ok(look)
}

pub(crate) async fn look(state: &PluginState, desk: &Experiments) -> Result<Pass, QueueError> {
    match pool_use(state, desk, state.clock.now()).await {
        Ok(pool) => Ok(Pass {
            pool: Some(pool),
            cluster_reachable: true,
        }),
        Err(error) if error.is_upstream() => {
            tracing::warn!(%error, "GPU shares free for the queue could not be counted");
            Ok(Pass {
                pool: None,
                cluster_reachable: false,
            })
        }
        Err(error) => Err(error),
    }
}

async fn admit_held(
    state: &PluginState,
    desk: &Experiments,
    holder: Uuid,
    jobs: &[TrackedJob],
    pass: &mut Pass,
) -> Result<usize, QueueError> {
    let db = state.db.pool();
    let mut held = 0;
    let mut waiting = 0;
    for job in jobs {
        let now = state.clock.now();
        let needs = u32::try_from(job.gpu_shares).unwrap_or(u32::MAX);
        let Some(room) = pass
            .pool
            .as_mut()
            .filter(|room| held == 0 && needs <= room.free)
        else {
            held += 1;
            continue;
        };
        let runs_until = now + time::Duration::hours(i64::from(job.max_run_hours.max(1)));
        let booked = within(desk.bookings.booked_between(
            &desk.settings.gpu_resource,
            now,
            runs_until,
        ))
        .await;
        match booked {
            Ok(booked) if needs.saturating_add(booked) <= room.free.saturating_add(room.booked) => {
            }
            Ok(_) => {
                tracing::info!(job = %job.id, "a queued job waits: it would still be running when a booked GPU session needs its share");
                held += 1;
                continue;
            }
            Err(error) => {
                tracing::warn!(job = %job.id, %error, "the bookings ahead of a queued job could not be read");
                pass.cluster_reachable = false;
                held += 1;
                continue;
            }
        }
        if !store::renew_admission_lease(db, holder, now + LEASE).await? {
            held += 1;
            continue;
        }
        match send(state, desk, job, now).await {
            Ok(true) => room.free -= needs,
            Ok(false) => {}
            Err(QueueError::NotReady(reason)) => {
                tracing::info!(job = %job.id, %reason, "a queued job waits for its dataset to reach the cluster");
                waiting += 1;
            }
            Err(error) if error.is_upstream() => {
                tracing::warn!(job = %job.id, %error, "a queued job could not be handed to the cluster");
                pass.cluster_reachable = false;
                held += 1;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(held + waiting)
}

async fn pool_use(
    state: &PluginState,
    desk: &Experiments,
    now: OffsetDateTime,
) -> Result<PoolUse, QueueError> {
    let free = service::free_shares(desk).await?;
    let booked = within(desk.bookings.booked_between(
        &desk.settings.gpu_resource,
        now,
        now + time::Duration::MINUTE,
    ))
    .await?;
    let starting =
        u32::try_from(store::starting_shares(state.db.pool()).await?).unwrap_or(u32::MAX);
    Ok(PoolUse {
        free: free.saturating_sub(booked).saturating_sub(starting),
        booked,
    })
}

async fn send(
    state: &PluginState,
    desk: &Experiments,
    job: &TrackedJob,
    now: OffsetDateTime,
) -> Result<bool, QueueError> {
    let db = state.db.pool();
    let workload = match startable(state, desk, job, now).await {
        Ok(workload) => workload,
        Err(QueueError::Invalid(outcome)) => {
            let change = Change {
                state: JobState::Stopped,
                outcome: Some(outcome),
            };
            store::transition(db, job.id, JobState::Waiting, &change, now).await?;
            return Ok(false);
        }
        Err(error) => return Err(error),
    };
    match within(desk.compute.create_workload(&workload)).await {
        Ok(_) | Err(QueueError::Compute(ComputeError::AlreadyExists { .. })) => {}
        Err(error) => return Err(error),
    }
    if store::mark_admitted(db, job, now).await? {
        Ok(true)
    } else {
        service::remove_workload(desk, &workload.namespace, &workload.name).await;
        Ok(false)
    }
}

async fn startable(
    state: &PluginState,
    desk: &Experiments,
    job: &TrackedJob,
    now: OffsetDateTime,
) -> Result<WorkloadSpec, QueueError> {
    let settings = &desk.settings;
    let (image, gpu_shares, max_run_hours) = service::checked_job(settings, job)?;
    let windows = store::approved_windows(state.db.pool(), job.owner_id, now).await?;
    domain::admit(gpu_shares, service::hours(max_run_hours), &windows, now).map_err(|refusal| {
        QueueError::Invalid(format!(
            "It did not start before its whole-GPU window ran out. {refusal}"
        ))
    })?;
    let owner = UserId::from_uuid(job.owner_id);
    let mounts = service::dataset_mounts(desk, owner, &job.datasets).await?;
    spec::workload(
        &Experiment {
            id: job.id,
            attempt: job.attempt,
            owner,
            image,
            command: &job.command,
            gpu_shares,
            max_run_hours,
            checkpoint_dir: &job.checkpoint_dir,
            datasets: &mounts,
        },
        settings,
    )
    .map_err(QueueError::Spec)
}

pub(crate) async fn schedule(
    executor: impl sqlx::PgExecutor<'_>,
    at: OffsetDateTime,
) -> Result<(), QueueError> {
    let payload = serde_json::to_value(AdmitJobs {}).map_err(QueueError::Encode)?;
    let key = format!("minute-{}", at.unix_timestamp().div_euclid(60));
    studio_db::store::enqueue_job(
        executor,
        &NewJob {
            id: RunnerJobId::generate(),
            kind: AdmitJobs::KIND,
            idempotency_key: &key,
            payload: &payload,
            max_attempts: AdmitJobs::MAX_ATTEMPTS,
            run_at: at,
        },
    )
    .await?;
    Ok(())
}

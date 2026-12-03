use std::future::Future;
use std::slice;
use std::sync::Arc;
use std::time::Duration;

use studio_compute::names::{Namespace, WorkloadName};
use studio_compute::provider::ComputeProvider;
use studio_compute::workload::WorkloadPhase;
use studio_plugin::{Caller, PluginState, UserId};
use studio_ports::gpu::GpuDevice;
use studio_ports::metrics::{GpuMetric, MetricsSource, Reading};
use studio_ports::value::InvalidValue;
use time::OffsetDateTime;

use crate::RUN_RESEARCH;
use crate::booking::{BookingId, Bookings};
use crate::config::Settings;
use crate::domain::{self, Metric, Refusal, RunScope, RunState};
use crate::error::FinetuneError;
use crate::job::{RunPlan, TrainingJob};
use crate::run::RunId;
use crate::store::{self, NewRun, TrackedRun};
use crate::template::{DatasetName, Epochs, LoraRank, Template};
use crate::view::{RunDetail, RunList, RunOptions};

pub(crate) const OUTBOUND_TIMEOUT: Duration = Duration::from_secs(10);
const STOP_GRACE: Duration = Duration::from_secs(120);
const MAX_NAME_CHARS: usize = 80;
const SAMPLED: [(Metric, GpuMetric); 2] = [
    (Metric::GpuMemoryUsedBytes, GpuMetric::MemoryUsed),
    (Metric::GpuUtilisationPercent, GpuMetric::Utilisation),
];

pub(crate) struct Trainer {
    pub(crate) settings: Settings,
    pub(crate) compute: Arc<dyn ComputeProvider>,
    pub(crate) bookings: Arc<dyn Bookings>,
    pub(crate) metrics: Arc<dyn MetricsSource>,
}

pub(crate) struct RunRequest {
    pub(crate) name: String,
    pub(crate) booking: BookingId,
    pub(crate) template: Template,
    pub(crate) base_model: String,
    pub(crate) dataset: String,
    pub(crate) lora_rank: u32,
    pub(crate) epochs: u32,
}

pub(crate) async fn options(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
) -> Result<RunOptions, FinetuneError> {
    let bookings = within(
        trainer
            .bookings
            .active_for(caller.user(), state.clock.now()),
    )
    .await?;
    Ok(RunOptions::new(
        scope_of(caller),
        &trainer.settings.models,
        &bookings,
    ))
}

pub(crate) async fn start(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
    request: RunRequest,
) -> Result<RunId, FinetuneError> {
    let invalid = |error: InvalidValue| FinetuneError::Invalid(error.to_string());
    let name = request.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(FinetuneError::Invalid(format!(
            "Give the run a name of 1 to {MAX_NAME_CHARS} characters, such as headlines-lora-2."
        )));
    }
    let model = trainer.settings.model(&request.base_model).ok_or_else(|| {
        FinetuneError::Invalid(format!(
            "{} is not in the base model catalogue. Choose one of the listed models.",
            request.base_model
        ))
    })?;
    let dataset = DatasetName::new(request.dataset).map_err(invalid)?;
    let rank = LoraRank::new(request.lora_rank).map_err(invalid)?;
    let epochs = Epochs::new(request.epochs).map_err(invalid)?;
    let now = state.clock.now();
    let found = within(trainer.bookings.booking(request.booking)).await?;
    let booking = domain::admit(caller.user(), scope_of(caller), found.as_ref(), model, now)?;
    if let Some(run) = store::live_run_in_booking(state.db.pool(), booking.id.as_uuid()).await? {
        return Err(Refusal::BookingBusy { run }.into());
    }
    let run = RunId::generate();
    let job = TrainingJob::render(
        &RunPlan {
            run,
            owner: caller.user(),
            booking,
            template: request.template,
            model,
            dataset: &dataset,
            rank,
            epochs,
        },
        &trainer.settings,
    )
    .map_err(FinetuneError::Spec)?;
    let manifest = job.manifest();
    within(trainer.bookings.close_session(booking.id)).await?;
    within(trainer.compute.create_workload(job.workload())).await?;
    let recorded = store::insert_run(
        state.db.pool(),
        &NewRun {
            id: run,
            owner: caller.user().as_uuid(),
            booking: booking.id.as_uuid(),
            name,
            template: request.template,
            base_model: model.name.as_str(),
            dataset: dataset.as_str(),
            lora_rank: column_integer(rank.get())?,
            epochs: column_integer(epochs.get())?,
            namespace: trainer.settings.namespace.as_str(),
            job_spec: &manifest,
            started_at: now,
        },
    )
    .await;
    if let Err(error) = recorded {
        remove_workload(trainer, &job.workload().namespace, &job.workload().name).await;
        return Err(if store::is_second_live_run(&error) {
            Refusal::BookingBusy {
                run: "Another run".to_owned(),
            }
            .into()
        } else {
            error.into()
        });
    }
    Ok(run)
}

pub(crate) async fn list(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
) -> Result<RunList, FinetuneError> {
    let owner = caller.user();
    let live = store::live_runs_of(state.db.pool(), owner.as_uuid()).await?;
    let mut cluster_reachable = true;
    for run in &live {
        cluster_reachable &= observe_reporting(state, trainer, owner, run).await?;
    }
    Ok(RunList {
        runs: store::runs_of(state.db.pool(), owner.as_uuid()).await?,
        cluster_reachable,
    })
}

pub(crate) async fn detail(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
    id: RunId,
) -> Result<RunDetail, FinetuneError> {
    let owner = caller.user();
    let pool = state.db.pool();
    let tracked = store::tracked_run(pool, id, owner.as_uuid())
        .await?
        .ok_or(FinetuneError::NotFound)?;
    let cluster_reachable =
        !tracked.state.is_live() || observe_reporting(state, trainer, owner, &tracked).await?;
    let run = store::run_of(pool, id, owner.as_uuid())
        .await?
        .ok_or(FinetuneError::NotFound)?;
    Ok(RunDetail {
        run,
        metrics: store::metrics_of(pool, id).await?,
        artefacts: store::artefacts_of(pool, id).await?,
        cluster_reachable,
    })
}

pub(crate) async fn stop(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
    id: RunId,
) -> Result<(), FinetuneError> {
    let tracked = store::tracked_run(state.db.pool(), id, caller.user().as_uuid())
        .await?
        .ok_or(FinetuneError::NotFound)?;
    let change = domain::stop(tracked.state).ok_or(FinetuneError::AlreadyFinished)?;
    let (namespace, name) = workload_of(&tracked)?;
    within(
        trainer
            .compute
            .delete_workload(&namespace, &name, STOP_GRACE),
    )
    .await?;
    let mut transaction = state.db.pool().begin().await?;
    if store::transition(
        &mut *transaction,
        id,
        tracked.state,
        &change,
        state.clock.now(),
    )
    .await?
    {
        record_artefacts(&mut transaction, trainer, id, change.state).await?;
    }
    transaction.commit().await?;
    Ok(())
}

fn scope_of(caller: &Caller) -> RunScope {
    if caller.holds(RUN_RESEARCH) {
        RunScope::Research
    } else {
        RunScope::Student
    }
}

async fn observe_reporting(
    state: &PluginState,
    trainer: &Trainer,
    owner: UserId,
    run: &TrackedRun,
) -> Result<bool, FinetuneError> {
    match observe(state, trainer, owner, run).await {
        Ok(()) => Ok(true),
        Err(error) if error.is_upstream() => {
            tracing::warn!(run = %run.id, %error, "the live state of a fine-tune run could not be read");
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

async fn observe(
    state: &PluginState,
    trainer: &Trainer,
    owner: UserId,
    run: &TrackedRun,
) -> Result<(), FinetuneError> {
    let (namespace, name) = workload_of(run)?;
    let workload = within(trainer.compute.workload(&namespace, &name)).await?;
    let booking = within(
        trainer
            .bookings
            .booking(BookingId::from_uuid(run.booking_id)),
    )
    .await?;
    let now = state.clock.now();
    let active = booking
        .as_ref()
        .is_some_and(|booking| domain::holds_now(booking, owner, now));
    let phase = workload.as_ref().map(|workload| &workload.phase);
    let samples = match (&booking, phase) {
        (Some(booking), Some(WorkloadPhase::Running)) => {
            sample(trainer, &booking.slice.device).await
        }
        _ => Vec::new(),
    };
    let mut transaction = state.db.pool().begin().await?;
    let mut applied = None;
    if let Some(change) = domain::observe(run.state, phase, active) {
        if store::transition(&mut *transaction, run.id, run.state, &change, now).await? {
            record_artefacts(&mut transaction, trainer, run.id, change.state).await?;
            applied = Some(change);
        }
    }
    let minute = start_of_minute(now);
    for (metric, value) in samples {
        store::insert_metric(&mut *transaction, run.id, metric, value, minute).await?;
    }
    transaction.commit().await?;
    if applied.is_some_and(|change| change.remove_workload) {
        remove_workload(trainer, &namespace, &name).await;
    }
    Ok(())
}

async fn record_artefacts(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    trainer: &Trainer,
    run: RunId,
    state: RunState,
) -> Result<(), FinetuneError> {
    for &kind in domain::artefacts(state) {
        let location = run.artefact(&trainer.settings.artefact_root, kind);
        store::insert_artefact(&mut **transaction, run, kind, &location).await?;
    }
    Ok(())
}

async fn sample(trainer: &Trainer, device: &GpuDevice) -> Vec<(Metric, f64)> {
    let mut samples = Vec::with_capacity(SAMPLED.len());
    for (metric, gpu_metric) in SAMPLED {
        let reading = tokio::time::timeout(
            OUTBOUND_TIMEOUT,
            trainer.metrics.gpu_now(gpu_metric, slice::from_ref(device)),
        )
        .await;
        match reading {
            Ok(Ok(readings)) => {
                samples.extend(readings.first().and_then(|reading| match reading.reading {
                    Reading::Value(value) => Some((metric, value)),
                    Reading::NoData => None,
                }));
            }
            Ok(Err(error)) => {
                tracing::warn!(?metric, %error, "a GPU reading for a fine-tune run was skipped");
            }
            Err(_) => {
                tracing::warn!(?metric, "a GPU reading for a fine-tune run timed out");
            }
        }
    }
    samples
}

async fn remove_workload(trainer: &Trainer, namespace: &Namespace, name: &WorkloadName) {
    if let Err(error) = within(trainer.compute.delete_workload(namespace, name, STOP_GRACE)).await {
        tracing::warn!(%namespace, %name, %error, "a fine-tune workload could not be removed; the booking reclaim will stop it");
    }
}

fn workload_of(run: &TrackedRun) -> Result<(Namespace, WorkloadName), FinetuneError> {
    Ok((
        Namespace::new(run.namespace.clone()).map_err(FinetuneError::Spec)?,
        run.id.workload_name().map_err(FinetuneError::Spec)?,
    ))
}

async fn within<T, E: Into<FinetuneError>>(
    call: impl Future<Output = Result<T, E>>,
) -> Result<T, FinetuneError> {
    tokio::time::timeout(OUTBOUND_TIMEOUT, call)
        .await
        .map_err(|_| FinetuneError::Timeout)?
        .map_err(Into::into)
}

fn column_integer(value: u32) -> Result<i32, FinetuneError> {
    i32::try_from(value)
        .map_err(|_| FinetuneError::Invalid(format!("{value} is larger than a run can record")))
}

fn start_of_minute(now: OffsetDateTime) -> OffsetDateTime {
    now.saturating_sub(
        time::Duration::seconds(i64::from(now.second()))
            + time::Duration::nanoseconds(i64::from(now.nanosecond())),
    )
}

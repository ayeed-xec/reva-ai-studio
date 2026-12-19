use std::collections::BTreeMap;
use std::future::Future;
use std::slice;
use std::sync::Arc;
use std::time::Duration;

use studio_compute::finetune::FinetuneSpace;
use studio_compute::names::{Namespace, WorkloadName};
use studio_compute::provider::ComputeProvider;
use studio_compute::workload::WorkloadPhase;
use studio_plugin::events::NotificationRequested;
use studio_plugin::{Caller, PluginState, UserId};
use studio_ports::datasets::DatasetLibrary;
use studio_ports::gpu::GpuDevice;
use studio_ports::metrics::{GpuMetric, MetricsSource, Reading};
use studio_ports::roster::Roster;
use studio_ports::value::InvalidValue;
use time::OffsetDateTime;

use crate::aidaptiv::files::DataRecipe;
use crate::aidaptiv::service as aidaptiv;
use crate::booking::{BookingId, Bookings};
use crate::class::{admission, report, service as class};
use crate::config::Settings;
use crate::domain::{self, ArtefactKind, Engine, Metric, Refusal, RunScope, RunState};
use crate::error::FinetuneError;
use crate::job::{RunPlan, TrainingJob};
use crate::run::RunId;
use crate::store::{self, NewRun, TrackedRun};
use crate::template::{BaseModel, DatasetName, Epochs, LoraRank, Template};
use crate::view::{RunDetail, RunList, RunOptions};
use crate::{OPEN_LAB_WINDOW, RUN_RESEARCH};

pub(crate) const OUTBOUND_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const STOP_GRACE: Duration = Duration::from_secs(120);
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
    pub(crate) roster: Arc<dyn Roster>,
    pub(crate) library: Arc<dyn DatasetLibrary>,
    pub(crate) space: Option<Arc<dyn FinetuneSpace>>,
}

pub(crate) struct RunRequest {
    pub(crate) name: String,
    pub(crate) engine: Engine,
    pub(crate) booking: Option<BookingId>,
    pub(crate) template: Template,
    pub(crate) base_model: String,
    pub(crate) dataset: String,
    pub(crate) lora_rank: u32,
    pub(crate) epochs: u32,
    pub(crate) data: Option<DataRecipe>,
    pub(crate) max_seq_len: Option<u32>,
    pub(crate) continue_from: Option<RunId>,
}

pub(crate) struct Checked<'a> {
    pub(crate) name: &'a str,
    pub(crate) model: &'a BaseModel,
    pub(crate) dataset: DatasetName,
    pub(crate) rank: LoraRank,
    pub(crate) epochs: Epochs,
}

impl<'a> Checked<'a> {
    pub(crate) fn of(trainer: &'a Trainer, request: &'a RunRequest) -> Result<Self, FinetuneError> {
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
        Ok(Self {
            name,
            model,
            dataset: DatasetName::new(request.dataset.clone()).map_err(invalid)?,
            rank: LoraRank::new(request.lora_rank).map_err(invalid)?,
            epochs: Epochs::new(request.epochs).map_err(invalid)?,
        })
    }
}

pub(crate) async fn options(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
) -> Result<RunOptions, FinetuneError> {
    let scope = scope_of(caller);
    let can_open_lab_windows = caller.holds(OPEN_LAB_WINDOW);
    if scope == RunScope::Research {
        let bookings = within(
            trainer
                .bookings
                .active_for(caller.user(), state.clock.now()),
        )
        .await?;
        let continuable = store::continuable_runs_of(state.db.pool(), caller.user().as_uuid())
            .await?
            .into_iter()
            .filter(|run| trainer.settings.model(&run.base_model).is_some())
            .collect();
        return Ok(RunOptions::research(
            &trainer.settings.models,
            &bookings,
            continuable,
            can_open_lab_windows,
            aidaptiv::option(trainer).await,
        ));
    }
    let class = class::options(state, trainer, caller).await?;
    Ok(RunOptions::class(class, can_open_lab_windows))
}

pub(crate) async fn start(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
    mut request: RunRequest,
) -> Result<RunId, FinetuneError> {
    if request.engine == Engine::Aidaptiv {
        if request.continue_from.is_some() {
            return Err(FinetuneError::Invalid(
                "Continuing an earlier run works on the Standard engine. Choose Standard, or start a new adapter.".to_owned(),
            ));
        }
        return aidaptiv::start(state, trainer, caller, &request).await;
    }
    if let Some(earlier) = request.continue_from {
        let (base_model, lora_rank) = continued(state, caller, earlier, request.template).await?;
        request.base_model = base_model;
        request.lora_rank = lora_rank;
    }
    let Checked {
        name,
        model,
        dataset,
        rank,
        epochs,
    } = Checked::of(trainer, &request)?;
    if request.template == Template::Full {
        return Err(FinetuneError::Invalid(
            "Full fine-tuning runs on the aiDAPTIV engine. Choose aiDAPTIV, or train LoRA or QLoRA adapters here.".to_owned(),
        ));
    }
    let booking_id = request.booking.ok_or(Refusal::ResearchInBooking)?;
    let now = state.clock.now();
    let found = within(trainer.bookings.booking(booking_id)).await?;
    let booking = domain::admit(caller.user(), found.as_ref(), now)?;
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
            now,
            stop_grace: STOP_GRACE,
            resume: request.continue_from,
        },
        &trainer.settings,
    )
    .map_err(FinetuneError::Spec)?;
    let manifest = serde_json::to_value(job.manifest()).map_err(FinetuneError::Encode)?;
    within(trainer.compute.create_workload(job.workload())).await?;
    if let Err(error) = within(trainer.bookings.close_session(booking.id)).await {
        remove_workload(trainer, &job.workload().namespace, &job.workload().name).await;
        return Err(error);
    }
    let recorded = store::insert_run(
        state.db.pool(),
        &NewRun {
            id: run,
            owner: caller.user().as_uuid(),
            booking: Some(booking.id.as_uuid()),
            engine: Engine::Standard,
            offload_claim: None,
            name,
            template: request.template,
            base_model: model.name.as_str(),
            dataset: dataset.as_str(),
            lora_rank: column_integer(rank.get())?,
            epochs: column_integer(epochs.get())?,
            namespace: trainer.settings.namespace.as_str(),
            job_spec: &manifest,
            started_at: now,
            continued_from: request.continue_from,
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

async fn continued(
    state: &PluginState,
    caller: &Caller,
    earlier: RunId,
    template: Template,
) -> Result<(String, u32), FinetuneError> {
    let run = store::run_of(state.db.pool(), earlier, caller.user().as_uuid())
        .await?
        .ok_or(Refusal::NotYourRun)?;
    if run.state != RunState::Succeeded || run.engine != Engine::Standard {
        return Err(Refusal::RunNotFinished { run: run.name }.into());
    }
    if run.template != template {
        return Err(Refusal::OtherTemplate {
            run: run.name,
            template: run.template.label(),
        }
        .into());
    }
    let rank = u32::try_from(run.lora_rank)
        .map_err(|_| FinetuneError::Invalid(format!("{} has no usable LoRA rank", run.name)))?;
    Ok((run.base_model, rank))
}

pub(crate) async fn list(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
) -> Result<RunList, FinetuneError> {
    let owner = caller.user();
    let live = store::live_runs_of(state.db.pool(), owner.as_uuid()).await?;
    let mut cluster_reachable = true;
    if live.iter().any(TrackedRun::is_class) {
        cluster_reachable &= class::admit_now(state, trainer).await;
    }
    for run in live.iter().filter(|run| !run.is_class()) {
        cluster_reachable &= observe_reporting(state, trainer, run).await?;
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
    let cluster_reachable = match tracked.state {
        RunState::Starting | RunState::Running if !tracked.is_class() => {
            observe_reporting(state, trainer, &tracked).await?
        }
        RunState::Waiting | RunState::Starting | RunState::Running => {
            class::admit_now(state, trainer).await
        }
        RunState::Succeeded | RunState::Failed | RunState::Stopped => true,
    };
    let run = store::run_of(pool, id, owner.as_uuid())
        .await?
        .ok_or(FinetuneError::NotFound)?;
    let queue = if run.state == RunState::Waiting {
        admission::place_of(state, trainer, id).await?
    } else {
        None
    };
    Ok(RunDetail {
        run,
        metrics: store::metrics_of(pool, id).await?,
        artefacts: store::artefacts_of(pool, id).await?,
        cluster_reachable,
        queue,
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
    if change.remove_workload && tracked.engine == Engine::Aidaptiv {
        aidaptiv::stop_job(trainer, tracked.id).await?;
    } else if change.remove_workload {
        let (namespace, name) = workload_of(&tracked)?;
        within(
            trainer
                .compute
                .delete_workload(&namespace, &name, STOP_GRACE),
        )
        .await?;
    }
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
        record_artefacts(&mut transaction, trainer, &tracked, change.state).await?;
    }
    transaction.commit().await?;
    if tracked.is_class() {
        class::admit_now(state, trainer).await;
    }
    Ok(())
}

pub(crate) fn scope_of(caller: &Caller) -> RunScope {
    if caller.holds(RUN_RESEARCH) {
        RunScope::Research
    } else {
        RunScope::Student
    }
}

pub(crate) async fn observe_reporting(
    state: &PluginState,
    trainer: &Trainer,
    run: &TrackedRun,
) -> Result<bool, FinetuneError> {
    match observe(state, trainer, run).await {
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
    run: &TrackedRun,
) -> Result<(), FinetuneError> {
    if run.engine == Engine::Aidaptiv {
        return aidaptiv::observe(state, trainer, run).await;
    }
    let (namespace, name) = workload_of(run)?;
    let workload = within(trainer.compute.workload(&namespace, &name)).await?;
    let now = state.clock.now();
    let owner = UserId::from_uuid(run.owner_id);
    let booking = match run.booking_id {
        Some(booking) => within(trainer.bookings.booking(BookingId::from_uuid(booking))).await?,
        None => None,
    };
    let active = run.booking_id.is_none()
        || booking
            .as_ref()
            .is_some_and(|booking| domain::holds_now(booking, owner, now));
    let phase = workload.as_ref().map(|workload| &workload.phase);
    let samples = match (&booking, phase) {
        (Some(booking), Some(WorkloadPhase::Running)) => {
            sample(trainer, &booking.slice.device).await
        }
        _ => Vec::new(),
    };
    let finished = report::read(
        workload
            .as_ref()
            .and_then(|workload| workload.report.as_deref()),
    );
    let mut transaction = state.db.pool().begin().await?;
    let mut applied = None;
    if let Some(mut change) = domain::observe(run.state, phase, active, now - run.started_at) {
        if let Some(finished) = &finished {
            report::explain(&mut change, finished);
        }
        if store::transition(&mut *transaction, run.id, run.state, &change, now).await? {
            record_artefacts(&mut transaction, trainer, run, change.state).await?;
            if let Some(finished) = &finished {
                report::record(&mut *transaction, run.id, finished).await?;
            }
            applied = Some(change);
        }
    }
    let minute = start_of_minute(now);
    for (metric, value) in samples {
        store::insert_metric(&mut *transaction, run.id, metric, value, minute).await?;
    }
    transaction.commit().await?;
    if let Some(change) = &applied {
        tell_owner(state, run, change);
    }
    if applied.is_some_and(|change| change.remove_workload) {
        remove_workload(trainer, &namespace, &name).await;
    }
    Ok(())
}

const RUN_FINISHED_TOPIC: &str = "finetune.run_finished";

fn tell_owner(state: &PluginState, run: &TrackedRun, change: &domain::Change) {
    let result = match change.state {
        RunState::Succeeded => "finished",
        RunState::Failed => "failed",
        _ => return,
    };
    state.publish(&NotificationRequested {
        recipient: UserId::from_uuid(run.owner_id),
        topic: RUN_FINISHED_TOPIC,
        reference: run.id.to_string(),
        facts: BTreeMap::from([
            ("run", run.template.label().to_owned()),
            ("result", result.to_owned()),
            ("detail", change.outcome.clone().unwrap_or_default()),
        ]),
    });
}

pub(crate) async fn record_artefacts(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    trainer: &Trainer,
    run: &TrackedRun,
    state: RunState,
) -> Result<(), FinetuneError> {
    let kinds: &[ArtefactKind] = match run.engine {
        Engine::Standard => domain::artefacts(state),
        Engine::Aidaptiv => aidaptiv::artefacts(run, state),
    };
    for &kind in kinds {
        let location = run.id.artefact(&trainer.settings.artefact_root, kind);
        store::insert_artefact(&mut **transaction, run.id, kind, &location).await?;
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

pub(crate) async fn remove_workload(trainer: &Trainer, namespace: &Namespace, name: &WorkloadName) {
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

pub(crate) async fn within<T, E: Into<FinetuneError>>(
    call: impl Future<Output = Result<T, E>>,
) -> Result<T, FinetuneError> {
    tokio::time::timeout(OUTBOUND_TIMEOUT, call)
        .await
        .map_err(|_| FinetuneError::Timeout)?
        .map_err(Into::into)
}

pub(crate) fn column_integer(value: u32) -> Result<i32, FinetuneError> {
    i32::try_from(value)
        .map_err(|_| FinetuneError::Invalid(format!("{value} is larger than a run can record")))
}

pub(crate) fn start_of_minute(now: OffsetDateTime) -> OffsetDateTime {
    now.saturating_sub(
        time::Duration::seconds(i64::from(now.second()))
            + time::Duration::nanoseconds(i64::from(now.nanosecond())),
    )
}

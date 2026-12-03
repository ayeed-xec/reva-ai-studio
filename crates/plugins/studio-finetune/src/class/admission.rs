use std::collections::BTreeSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use studio_compute::provider::ComputeError;
use studio_compute::workload::WorkloadPhase;
use studio_db::jobs::{JobId as RunnerJobId, NewJob};
use studio_plugin::{Job, JobHandler, PluginState, UserId};
use studio_ports::roster::PersonId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::class::config::ClassPool;
use crate::class::estimate::Recipe;
use crate::class::rules::{self, Room, SliceLoad, Waiting};
use crate::class::spec::{self, ClassPlan};
use crate::class::store::{self, Admission, WaitingRun};
use crate::domain::{Change, RunState};
use crate::error::FinetuneError;
use crate::job;
use crate::service::{self, Trainer, within};
use crate::store as runs;
use crate::template::Template;

const NEXT_PASS: time::Duration = time::Duration::MINUTE;
const MODEL_WITHDRAWN: &str = "This model is no longer offered for class runs, so the run was taken out of the queue. Start a new run with one of the listed models.";
const DATASET_GONE: &str = "The dataset for this run is no longer available, so the run was taken out of the queue. Upload the dataset again and start a new run.";

#[derive(Serialize, Deserialize)]
pub(crate) struct AdmitClassRuns {}

impl Job for AdmitClassRuns {
    const KIND: &'static str = "finetune.admit_class_runs";
}

#[derive(Serialize)]
pub(crate) struct QueuePlace {
    pub(crate) ahead: usize,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) expected_start: OffsetDateTime,
}

pub(crate) fn handler(trainer: Arc<Trainer>) -> JobHandler {
    JobHandler::new(move |_: AdmitClassRuns, state: PluginState| {
        let trainer = Arc::clone(&trainer);
        async move { run(&state, &trainer).await.map(drop) }
    })
}

pub(crate) async fn run(state: &PluginState, trainer: &Trainer) -> Result<bool, FinetuneError> {
    let Some(class) = &trainer.settings.class else {
        return Ok(true);
    };
    let db = state.db.pool();
    let now = state.clock.now();
    let mut guard = db.begin().await?;
    if !store::try_admission_lock(&mut *guard).await? {
        return Ok(true);
    }
    let live = store::live_class_runs(db).await?;
    let mut reachable = true;
    for run in &live {
        reachable &= service::observe_reporting(state, trainer, run).await?;
    }
    let ready = match ready_slices(trainer, class).await {
        Ok(ready) => ready,
        Err(error) if error.is_upstream() => {
            tracing::warn!(%error, "the class GPU runners could not be checked");
            reachable = false;
            Vec::new()
        }
        Err(error) => return Err(error),
    };
    let waiting = store::waiting_runs(db).await?;
    if !waiting.is_empty() && !ready.is_empty() {
        reachable &= admit_waiting(state, trainer, class, &waiting, &ready, now).await?;
    }
    if !(live.is_empty() && waiting.is_empty()) {
        schedule(&mut *guard, now + NEXT_PASS).await?;
    }
    guard.commit().await?;
    Ok(reachable)
}

pub(crate) async fn place_of(
    state: &PluginState,
    trainer: &Trainer,
    run: crate::run::RunId,
) -> Result<Option<QueuePlace>, FinetuneError> {
    let Some(class) = &trainer.settings.class else {
        return Ok(None);
    };
    let db = state.db.pool();
    let now = state.clock.now();
    let waiting = store::waiting_runs(db).await?;
    let queue = ordered(state, trainer, &waiting, now).await?;
    let Some(ahead) = queue.iter().position(|waiting| waiting.run == run) else {
        return Ok(None);
    };
    let ends = store::admitted_runs(db)
        .await?
        .into_iter()
        .map(|admitted| {
            admitted.admitted_at + time::Duration::minutes(i64::from(admitted.time_limit_minutes))
        })
        .collect();
    Ok(Some(QueuePlace {
        ahead,
        expected_start: rules::expected_start(ahead, ends, class.run_minutes.get(), now),
    }))
}

pub(crate) async fn minutes_used_today(
    state: &PluginState,
    class: &ClassPool,
    owner: Uuid,
) -> Result<u32, FinetuneError> {
    let now = state.clock.now();
    let day = rules::day_around(now, class.offset);
    let spans = store::spans_since(state.db.pool(), owner, day.0).await?;
    Ok(rules::minutes_used(&spans, day, now))
}

pub(crate) fn room(class: &ClassPool) -> Room {
    Room {
        budget_mib: class.budget_mib,
        runs_per_slice: class.runs_per_slice.get(),
    }
}

async fn admit_waiting(
    state: &PluginState,
    trainer: &Trainer,
    class: &ClassPool,
    waiting: &[WaitingRun],
    ready: &[u16],
    now: OffsetDateTime,
) -> Result<bool, FinetuneError> {
    let admitted = store::admitted_runs(state.db.pool()).await?;
    let mut loads: Vec<SliceLoad> = ready
        .iter()
        .map(|&slice| {
            let on_slice = admitted
                .iter()
                .filter(|run| u16::try_from(run.class_slice).ok() == Some(slice));
            SliceLoad {
                slice,
                reserved_mib: on_slice.clone().fold(0, |total, run| {
                    total.saturating_add(u32::try_from(run.reserved_mib).unwrap_or(u32::MAX))
                }),
                runs: u32::try_from(on_slice.count()).unwrap_or(u32::MAX),
            }
        })
        .collect();
    let queue = ordered(state, trainer, waiting, now).await?;
    for placement in rules::admit_in_order(&queue, &mut loads, room(class)) {
        let Some(run) = waiting.iter().find(|run| run.id == placement.run) else {
            continue;
        };
        match start(state, trainer, class, run, placement.slice).await {
            Ok(()) => {}
            Err(error) if error.is_upstream() => {
                tracing::warn!(run = %run.id, %error, "a class run could not be handed to the class GPU");
                return Ok(false);
            }
            Err(error) => return Err(error),
        }
    }
    Ok(true)
}

async fn ordered(
    state: &PluginState,
    trainer: &Trainer,
    waiting: &[WaitingRun],
    now: OffsetDateTime,
) -> Result<Vec<Waiting>, FinetuneError> {
    let open: BTreeSet<Uuid> = store::windows_ending_after(state.db.pool(), now)
        .await?
        .into_iter()
        .filter(|window| window.starts_at <= now)
        .map(|window| window.batch_id)
        .collect();
    let mut queue = Vec::with_capacity(waiting.len());
    for run in waiting {
        let in_lab_window = !open.is_empty()
            && within(trainer.roster.batches_of(PersonId::from_uuid(run.owner_id)))
                .await?
                .iter()
                .any(|batch| open.contains(&batch.as_uuid()));
        queue.push(Waiting {
            run: run.id,
            queued_at: run.started_at,
            in_lab_window,
            need_mib: u32::try_from(run.reserved_mib).unwrap_or(u32::MAX),
        });
    }
    rules::queue_order(&mut queue);
    Ok(queue)
}

async fn ready_slices(trainer: &Trainer, class: &ClassPool) -> Result<Vec<u16>, FinetuneError> {
    let settings = &trainer.settings;
    let mut ready = Vec::new();
    for slice in 0..class.slices.get() {
        let name = spec::runner_name(slice).map_err(FinetuneError::Spec)?;
        match within(trainer.compute.workload(&settings.namespace, &name)).await? {
            None => {
                let runner = spec::runner(settings, class, slice).map_err(FinetuneError::Spec)?;
                match within(trainer.compute.create_workload(&runner)).await {
                    Ok(_) | Err(FinetuneError::Compute(ComputeError::AlreadyExists { .. })) => {}
                    Err(error) => return Err(error),
                }
            }
            Some(runner) => match runner.phase {
                WorkloadPhase::Running => ready.push(slice),
                WorkloadPhase::Succeeded | WorkloadPhase::Failed(_) => {
                    service::remove_workload(trainer, &settings.namespace, &name).await;
                }
                WorkloadPhase::Pending | WorkloadPhase::Terminating => {}
            },
        }
    }
    Ok(ready)
}

async fn start(
    state: &PluginState,
    trainer: &Trainer,
    class: &ClassPool,
    run: &WaitingRun,
    slice: u16,
) -> Result<(), FinetuneError> {
    let db = state.db.pool();
    let now = state.clock.now();
    let Some(model) = class.model(&run.base_model) else {
        return withdraw(state, run, MODEL_WITHDRAWN).await;
    };
    let Some(dataset) = store::dataset_content(db, run.owner_id, &run.dataset).await? else {
        return withdraw(state, run, DATASET_GONE).await;
    };
    let used = minutes_used_today(state, class, run.owner_id).await?;
    let minutes = rules::time_limit(class.run_minutes.get(), class.daily_minutes.get(), used);
    let whole = |value: i32| u32::try_from(value).unwrap_or(1);
    let plan = ClassPlan {
        run: run.id,
        owner: UserId::from_uuid(run.owner_id),
        slice,
        model,
        recipe: Recipe {
            parameters_millions: model.parameters_millions.get(),
            template: Template::Qlora,
            lora_rank: whole(run.lora_rank),
            micro_batch: whole(run.micro_batch),
            seq_len: whole(run.seq_len),
        },
        epochs: whole(run.epochs),
        reserved_mib: whole(run.reserved_mib),
        minutes,
        dataset: &dataset,
    };
    let workload = spec::handle(&plan, &trainer.settings, class).map_err(FinetuneError::Spec)?;
    let manifest = job::manifest_of(&workload);
    match within(trainer.compute.create_workload(&workload)).await {
        Ok(_) | Err(FinetuneError::Compute(ComputeError::AlreadyExists { .. })) => {}
        Err(error) => return Err(error),
    }
    let admitted = store::admit(
        db,
        &Admission {
            id: run.id,
            slice: i16::try_from(slice).unwrap_or(i16::MAX),
            minutes: i32::try_from(minutes).unwrap_or(i32::MAX),
            job_spec: &manifest,
            at: now,
        },
    )
    .await?;
    if !admitted {
        service::remove_workload(trainer, &workload.namespace, &workload.name).await;
    }
    Ok(())
}

async fn withdraw(
    state: &PluginState,
    run: &WaitingRun,
    reason: &str,
) -> Result<(), FinetuneError> {
    let change = Change {
        state: RunState::Stopped,
        outcome: Some(reason.to_owned()),
        remove_workload: false,
    };
    runs::transition(
        state.db.pool(),
        run.id,
        RunState::Waiting,
        &change,
        state.clock.now(),
    )
    .await?;
    Ok(())
}

pub(crate) async fn schedule(
    executor: impl sqlx::PgExecutor<'_>,
    at: OffsetDateTime,
) -> Result<(), FinetuneError> {
    let payload = serde_json::to_value(AdmitClassRuns {}).map_err(FinetuneError::Encode)?;
    let key = format!("minute-{}", at.unix_timestamp().div_euclid(60));
    studio_db::store::enqueue_job(
        executor,
        &NewJob {
            id: RunnerJobId::generate(),
            kind: AdmitClassRuns::KIND,
            idempotency_key: &key,
            payload: &payload,
            max_attempts: AdmitClassRuns::MAX_ATTEMPTS,
            run_at: at,
        },
    )
    .await?;
    Ok(())
}

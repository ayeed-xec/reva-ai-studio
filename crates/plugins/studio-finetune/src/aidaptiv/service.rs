use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;
use studio_compute::finetune::{FinetuneSpace, JOB_PREFIX, OffloadUse, offload_use};
use studio_compute::provider::ComputeError;
use studio_compute::workload::WorkloadPhase;
use studio_plugin::{Caller, PluginState, UserId};

use crate::aidaptiv::config::AidaptivSettings;
use crate::aidaptiv::files::{self, DataRecipe, Files, Plan, SeqLen, Strategy};
use crate::aidaptiv::job::{self, JobPlan};
use crate::aidaptiv::progress;
use crate::domain::{self, Engine, Metric, Refusal, RunScope, RunState};
use crate::error::FinetuneError;
use crate::run::RunId;
use crate::service::{
    Checked, RunRequest, STOP_GRACE, Trainer, column_integer, record_artefacts, scope_of,
    start_of_minute, within,
};
use crate::store::{self, NewRun, TrackedRun};
use crate::template::Template;

const LOG_LINES: u32 = 200;

#[derive(Serialize)]
pub(crate) struct DryRun {
    job_name: String,
    offload_claim: String,
    files: Files,
    job: Value,
}

#[derive(Serialize)]
pub(crate) struct AidaptivOption {
    slice_memory_gib: u32,
    free_slots: Option<usize>,
    total_slots: Option<usize>,
    templates: [Template; 2],
}

struct Prepared {
    run: RunId,
    name: String,
    slot: String,
    total: usize,
    files: Files,
    manifest: Value,
}

pub(crate) fn job_name(run: RunId) -> String {
    format!("{JOB_PREFIX}{}", run.as_uuid().simple())
}

fn engine(
    trainer: &Trainer,
) -> Result<(&AidaptivSettings, &Arc<dyn FinetuneSpace>), FinetuneError> {
    trainer
        .settings
        .aidaptiv
        .as_ref()
        .zip(trainer.space.as_ref())
        .ok_or(FinetuneError::AidaptivOff)
}

pub(crate) async fn option(trainer: &Trainer) -> Option<AidaptivOption> {
    let (aidaptiv, space) = engine(trainer).ok()?;
    let usage = usage(space.as_ref()).await;
    if let Err(error) = &usage {
        tracing::warn!(%error, "free aiDAPTIV slots could not be read");
    }
    let usage = usage.ok();
    Some(AidaptivOption {
        slice_memory_gib: aidaptiv.slice_memory_gib.get(),
        free_slots: usage.as_ref().map(OffloadUse::free),
        total_slots: usage.as_ref().map(OffloadUse::total),
        templates: Template::AIDAPTIV,
    })
}

async fn usage(space: &dyn FinetuneSpace) -> Result<OffloadUse, FinetuneError> {
    let settings = within(space.settings()).await?;
    let pods = within(space.session_pods()).await?;
    Ok(offload_use(&settings.offload_slots(), &pods))
}

async fn prepare(
    trainer: &Trainer,
    owner: UserId,
    request: &RunRequest,
) -> Result<Prepared, FinetuneError> {
    let (aidaptiv, space) = engine(trainer)?;
    let checked = Checked::of(trainer, request)?;
    if !Template::AIDAPTIV.contains(&request.template) {
        return Err(FinetuneError::Invalid(
            "aiDAPTIV trains LoRA adapters or the full model. Choose LoRA or Full fine-tune."
                .to_owned(),
        ));
    }
    let recipe = request.data.clone().unwrap_or(DataRecipe {
        strategy: Strategy::Qa,
        question_key: None,
        answer_key: None,
        rag_keys: Vec::new(),
        text_key: None,
        system_prompt: None,
        user_prompt: None,
    });
    let data = recipe.plan().map_err(FinetuneError::Invalid)?;
    let seq_len = SeqLen::new(request.max_seq_len).map_err(FinetuneError::Invalid)?;
    let usage = usage(space.as_ref()).await?;
    if usage.total() == 0 {
        return Err(FinetuneError::AidaptivOff);
    }
    let slot = usage
        .first_free()
        .ok_or(Refusal::OffloadFull {
            total: usage.total(),
        })?
        .to_owned();
    let run = RunId::generate();
    let name = job_name(run);
    let plan = Plan {
        run,
        model: checked.model,
        dataset: &checked.dataset,
        method: request.template,
        rank: checked.rank,
        epochs: checked.epochs,
        seq_len,
        data: &data,
        artefact_root: &trainer.settings.artefact_root,
        training: &aidaptiv.training,
    };
    let files = plan.files();
    let manifest = job::manifest(
        &JobPlan {
            name: &name,
            owner,
            offload_claim: &slot,
            plan: &plan,
            files: &files,
        },
        aidaptiv,
    );
    Ok(Prepared {
        run,
        name,
        slot,
        total: usage.total(),
        files,
        manifest,
    })
}

pub(crate) async fn dry_run(
    trainer: &Trainer,
    caller: &Caller,
    request: &RunRequest,
) -> Result<DryRun, FinetuneError> {
    let prepared = prepare(trainer, caller.user(), request).await?;
    Ok(DryRun {
        job_name: prepared.name,
        offload_claim: prepared.slot,
        files: prepared.files,
        job: prepared.manifest,
    })
}

pub(crate) async fn start(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
    request: &RunRequest,
) -> Result<RunId, FinetuneError> {
    if scope_of(caller) != RunScope::Research {
        return Err(Refusal::AidaptivForResearchers.into());
    }
    let prepared = prepare(trainer, caller.user(), request).await?;
    let (_, space) = engine(trainer)?;
    within(space.start_job(&prepared.name, &prepared.manifest.to_string())).await?;
    let recorded = store::insert_run(
        state.db.pool(),
        &NewRun {
            id: prepared.run,
            owner: caller.user().as_uuid(),
            booking: None,
            engine: Engine::Aidaptiv,
            offload_claim: Some(&prepared.slot),
            name: request.name.trim(),
            template: request.template,
            base_model: &request.base_model,
            dataset: &request.dataset,
            lora_rank: column_integer(request.lora_rank)?,
            epochs: column_integer(request.epochs)?,
            namespace: studio_compute::finetune::NAMESPACE,
            job_spec: &prepared.manifest,
            started_at: state.clock.now(),
            continued_from: None,
        },
    )
    .await;
    if let Err(error) = recorded {
        remove(space.as_ref(), &prepared.name).await;
        return Err(if store::is_slot_taken(&error) {
            Refusal::OffloadFull {
                total: prepared.total,
            }
            .into()
        } else {
            error.into()
        });
    }
    Ok(prepared.run)
}

pub(crate) async fn stop_job(trainer: &Trainer, run: RunId) -> Result<(), FinetuneError> {
    let space = trainer.space.as_ref().ok_or_else(unreachable)?;
    within(space.stop_job(&job_name(run), STOP_GRACE)).await
}

async fn remove(space: &dyn FinetuneSpace, name: &str) {
    if let Err(error) = within(space.stop_job(name, STOP_GRACE)).await {
        tracing::warn!(job = name, %error, "an aiDAPTIV job could not be removed; remove it in the cluster console");
    }
}

fn unreachable() -> FinetuneError {
    ComputeError::Unavailable("aiDAPTIV is not set up on this server".to_owned()).into()
}

pub(crate) async fn observe(
    state: &PluginState,
    trainer: &Trainer,
    run: &TrackedRun,
) -> Result<(), FinetuneError> {
    let space = trainer.space.as_ref().ok_or_else(unreachable)?;
    let name = job_name(run.id);
    let phase = within(space.job(&name)).await?;
    let log = match phase {
        None | Some(WorkloadPhase::Pending) => None,
        Some(_) => within(space.job_log(&name, LOG_LINES))
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(run = %run.id, %error, "the aiDAPTIV job log could not be read");
                None
            }),
    };
    let mut change = domain::observe(run.state, phase.as_ref(), true, time::Duration::ZERO);
    if let (Some(change), Some(problem)) = (
        change
            .as_mut()
            .filter(|change| change.state == RunState::Failed),
        log.as_deref().and_then(progress::last_problem),
    ) {
        change.outcome = Some(format!("The training job failed: {problem}"));
    }
    let progress = log.as_deref().map(progress::read).unwrap_or_default();
    let now = state.clock.now();
    let mut transaction = state.db.pool().begin().await?;
    if let Some(change) = &change
        && store::transition(&mut *transaction, run.id, run.state, change, now).await?
    {
        record_artefacts(&mut transaction, trainer, run, change.state).await?;
    }
    let minute = start_of_minute(now);
    for (metric, value) in [
        (Metric::TrainingLoss, progress.loss),
        (Metric::TrainingStep, progress.step),
    ] {
        if let Some(value) = value {
            store::insert_metric(&mut *transaction, run.id, metric, value, minute).await?;
        }
    }
    transaction.commit().await?;
    if change.is_some_and(|change| change.remove_workload) {
        remove(space.as_ref(), &name).await;
    }
    Ok(())
}

pub(crate) fn artefacts(run: &TrackedRun, state: RunState) -> &'static [domain::ArtefactKind] {
    match state {
        RunState::Succeeded => files::artefacts(run.template, true),
        RunState::Failed | RunState::Stopped => files::artefacts(run.template, false),
        RunState::Waiting | RunState::Starting | RunState::Running => &[],
    }
}

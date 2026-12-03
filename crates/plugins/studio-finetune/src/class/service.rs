use serde::Deserialize;
use studio_plugin::{Caller, PluginState};
use studio_ports::roster::PersonId;
use uuid::Uuid;

use crate::class::admission;
use crate::class::config::ClassPool;
use crate::class::dataset;
use crate::class::estimate::{self, Recipe};
use crate::class::rules;
use crate::class::store::{self, DatasetSummary, NewClassRun, NewDataset};
use crate::class::view::{
    ClassModel, ClassOptions, ClassQueue, ClassRecipe, LabWindowView, LibraryDataset,
};
use crate::class::windows;
use crate::domain::{Refusal, RunScope};
use crate::error::FinetuneError;
use crate::run::RunId;
use crate::service::{Trainer, column_integer, scope_of, within};
use crate::template::Template;

const MAX_NAME_CHARS: usize = 80;
pub(crate) const LORA_RANKS: [u32; 2] = [8, 16];
pub(crate) const SEQ_LENS: [u32; 3] = [256, 512, 1_024];
pub(crate) const MAX_MICRO_BATCH: u32 = 4;
pub(crate) const MAX_EPOCHS: u32 = 3;
pub(crate) const DEFAULTS: ClassRecipe = ClassRecipe {
    lora_rank: 16,
    micro_batch: 2,
    seq_len: 512,
    epochs: 1,
};
const MIB_PER_GIB: f64 = 1_024.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ClassRunRequest {
    pub(crate) name: String,
    pub(crate) base_model: String,
    pub(crate) dataset_id: Uuid,
    pub(crate) lora_rank: u32,
    pub(crate) micro_batch: u32,
    pub(crate) seq_len: u32,
    pub(crate) epochs: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DatasetUpload {
    pub(crate) name: String,
    pub(crate) content: String,
}

pub(crate) fn pool(trainer: &Trainer) -> Result<&ClassPool, FinetuneError> {
    trainer
        .settings
        .class
        .as_ref()
        .ok_or(FinetuneError::ClassOff)
}

pub(crate) async fn options(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
) -> Result<Option<ClassOptions>, FinetuneError> {
    let Some(class) = &trainer.settings.class else {
        return Ok(None);
    };
    let db = state.db.pool();
    let owner = caller.user().as_uuid();
    let used = admission::minutes_used_today(state, class, owner).await?;
    let models = class
        .models
        .iter()
        .map(|model| ClassModel {
            id: model.name.to_string(),
            label: model.label.clone(),
            parameters_millions: model.parameters_millions.get(),
            needs_mib: estimate::vram_mib(&recipe(model.parameters_millions.get(), &DEFAULTS)),
        })
        .collect();
    Ok(Some(ClassOptions {
        models,
        datasets: store::datasets_of(db, owner).await?,
        library: library_datasets(trainer, class, owner).await,
        defaults: DEFAULTS,
        lora_ranks: LORA_RANKS,
        seq_lens: SEQ_LENS,
        max_micro_batch: MAX_MICRO_BATCH,
        max_epochs: MAX_EPOCHS,
        budget_mib: class.budget_mib,
        slice_memory_gib: class.slice_memory_gib.get(),
        runs_per_share: class.runs_per_slice.get(),
        gpu_shares: class.slices.get(),
        run_minutes: class.run_minutes.get(),
        daily_minutes: class.daily_minutes.get(),
        minutes_left: class.daily_minutes.get().saturating_sub(used),
        dataset_max_kib: class.dataset_max_bytes / 1_024,
        lab_windows: open_windows_for(state, trainer, caller).await,
        queue: ClassQueue {
            waiting: store::waiting_runs(db).await?.len(),
            training: store::admitted_runs(db).await?.len(),
        },
    }))
}

pub(crate) async fn submit(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
    request: ClassRunRequest,
) -> Result<RunId, FinetuneError> {
    if scope_of(caller) == RunScope::Research {
        return Err(Refusal::ResearchInBooking.into());
    }
    let class = pool(trainer)?;
    allowed_batch(state, trainer, caller).await?;
    let name = request.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(FinetuneError::Invalid(format!(
            "Give the run a name of 1 to {MAX_NAME_CHARS} characters, such as headlines-qlora-1."
        )));
    }
    let model = class.model(&request.base_model).ok_or_else(|| {
        FinetuneError::Invalid(format!(
            "{} is not offered for class runs. Choose one of the listed models.",
            request.base_model
        ))
    })?;
    let chosen = check_recipe(&request)?;
    let db = state.db.pool();
    let owner = caller.user().as_uuid();
    let dataset = match store::dataset_name(db, owner, request.dataset_id).await? {
        Some(name) => name,
        None => library_copy(state, trainer, class, owner, request.dataset_id).await?,
    };
    let needs_mib = estimate::vram_mib(&recipe(model.parameters_millions.get(), &chosen));
    if !rules::fits_empty_slice(needs_mib, admission::room(class)) {
        return Err(Refusal::TooBigForClassGpu {
            model: model.label.clone(),
            needs_gb: gigabytes(needs_mib),
            budget_gb: gigabytes(class.budget_mib),
        }
        .into());
    }
    if let Some(run) = store::active_run_of(db, owner).await? {
        return Err(Refusal::ClassRunActive { run }.into());
    }
    if admission::minutes_used_today(state, class, owner).await? >= class.daily_minutes.get() {
        return Err(Refusal::NoMinutesLeft {
            daily: class.daily_minutes.get(),
        }
        .into());
    }
    let run = RunId::generate();
    let inserted = store::insert_waiting_run(
        db,
        &NewClassRun {
            id: run,
            owner,
            name,
            base_model: model.name.as_str(),
            dataset: &dataset,
            lora_rank: column_integer(chosen.lora_rank)?,
            epochs: column_integer(chosen.epochs)?,
            micro_batch: column_integer(chosen.micro_batch)?,
            seq_len: column_integer(chosen.seq_len)?,
            reserved_mib: column_integer(needs_mib)?,
            namespace: trainer.settings.namespace.as_str(),
            queued_at: state.clock.now(),
        },
    )
    .await;
    if let Err(error) = inserted {
        return Err(if store::is_second_active_run(&error) {
            Refusal::ClassRunActive {
                run: "Another run".to_owned(),
            }
            .into()
        } else {
            error.into()
        });
    }
    admit_now(state, trainer).await;
    Ok(run)
}

pub(crate) async fn admit_now(state: &PluginState, trainer: &Trainer) -> bool {
    match admission::run(state, trainer).await {
        Ok(reachable) => reachable,
        Err(error) => {
            tracing::warn!(%error, "the class queue could not be advanced");
            false
        }
    }
}

pub(crate) async fn upload(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
    upload: DatasetUpload,
) -> Result<Uuid, FinetuneError> {
    let class = pool(trainer)?;
    let name = upload.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(FinetuneError::Invalid(format!(
            "Give the dataset a name of 1 to {MAX_NAME_CHARS} characters, such as quiz-answers."
        )));
    }
    let examples = dataset::examples_in(&upload.content, class.dataset_max_bytes)
        .map_err(|refusal| FinetuneError::Invalid(refusal.to_string()))?;
    let id = Uuid::now_v7();
    let inserted = store::insert_dataset(
        state.db.pool(),
        &NewDataset {
            id,
            owner: caller.user().as_uuid(),
            name,
            content: &upload.content,
            examples: column_integer(examples)?,
            bytes: i32::try_from(upload.content.len()).unwrap_or(i32::MAX),
            at: state.clock.now(),
        },
    )
    .await;
    match inserted {
        Ok(()) => Ok(id),
        Err(error) if store::is_second_dataset_name(&error) => Err(FinetuneError::Invalid(
            format!("You already have a dataset named {name}. Choose another name."),
        )),
        Err(error) => Err(error.into()),
    }
}

pub(crate) async fn datasets(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
) -> Result<(Vec<DatasetSummary>, Vec<LibraryDataset>), FinetuneError> {
    let class = pool(trainer)?;
    let owner = caller.user().as_uuid();
    Ok((
        store::datasets_of(state.db.pool(), owner).await?,
        library_datasets(trainer, class, owner).await,
    ))
}

fn library_limit(class: &ClassPool) -> u64 {
    u64::try_from(class.dataset_max_bytes).unwrap_or(u64::MAX)
}

async fn library_datasets(
    trainer: &Trainer,
    class: &ClassPool,
    owner: Uuid,
) -> Vec<LibraryDataset> {
    match trainer
        .library
        .small_text_datasets(PersonId::from_uuid(owner), library_limit(class))
        .await
    {
        Ok(datasets) => datasets
            .into_iter()
            .map(|dataset| LibraryDataset {
                id: dataset.id,
                name: dataset.name,
                version: dataset.version,
                bytes: dataset.bytes,
                created_at: dataset.created_at,
            })
            .collect(),
        Err(error) => {
            tracing::warn!(%error, "the class picker shows no library datasets");
            Vec::new()
        }
    }
}

async fn library_copy(
    state: &PluginState,
    trainer: &Trainer,
    class: &ClassPool,
    owner: Uuid,
    dataset: Uuid,
) -> Result<String, FinetuneError> {
    let text = trainer
        .library
        .small_text(PersonId::from_uuid(owner), dataset, library_limit(class))
        .await?
        .ok_or_else(|| {
            FinetuneError::Invalid(
                "That dataset is not one of yours. Upload a dataset, then choose it for the run."
                    .to_owned(),
            )
        })?;
    let examples = dataset::examples_in(&text.content, class.dataset_max_bytes)
        .map_err(|refusal| FinetuneError::Invalid(refusal.to_string()))?;
    let name = format!("{} (library v{})", text.name, text.version);
    store::keep_library_copy(
        state.db.pool(),
        &NewDataset {
            id: Uuid::now_v7(),
            owner,
            name: &name,
            content: &text.content,
            examples: column_integer(examples)?,
            bytes: i32::try_from(text.content.len()).unwrap_or(i32::MAX),
            at: state.clock.now(),
        },
    )
    .await?;
    Ok(name)
}

fn check_recipe(request: &ClassRunRequest) -> Result<ClassRecipe, FinetuneError> {
    let invalid = |message: &str| Err(FinetuneError::Invalid(message.to_owned()));
    if !LORA_RANKS.contains(&request.lora_rank) {
        return invalid("Choose a LoRA rank of 8 or 16 for class runs.");
    }
    if !(1..=MAX_MICRO_BATCH).contains(&request.micro_batch) {
        return invalid("Choose a micro-batch of 1 to 4 examples.");
    }
    if !SEQ_LENS.contains(&request.seq_len) {
        return invalid("Choose a sequence length of 256, 512 or 1024 tokens.");
    }
    if !(1..=MAX_EPOCHS).contains(&request.epochs) {
        return invalid("Choose 1 to 3 passes over your dataset.");
    }
    Ok(ClassRecipe {
        lora_rank: request.lora_rank,
        micro_batch: request.micro_batch,
        seq_len: request.seq_len,
        epochs: request.epochs,
    })
}

fn recipe(parameters_millions: u32, chosen: &ClassRecipe) -> Recipe {
    Recipe {
        parameters_millions,
        template: Template::Qlora,
        lora_rank: chosen.lora_rank,
        micro_batch: chosen.micro_batch,
        seq_len: chosen.seq_len,
    }
}

fn gigabytes(mib: u32) -> String {
    format!("{:.1}", f64::from(mib) / MIB_PER_GIB)
}

async fn allowed_batch(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
) -> Result<(), FinetuneError> {
    let rule = state.policy().batches(&crate::CLASS_BATCHES);
    if rule.all {
        return Ok(());
    }
    let batches = within(
        trainer
            .roster
            .batches_of(PersonId::from_uuid(caller.user().as_uuid())),
    )
    .await?;
    if rule.allows_any(batches.iter().map(|batch| batch.as_uuid())) {
        Ok(())
    } else {
        Err(FinetuneError::BatchNotAllowed)
    }
}

pub(crate) async fn class_work(state: &PluginState) -> Result<Vec<String>, FinetuneError> {
    let db = state.db.pool();
    let live = store::live_class_runs(db).await?.len();
    let waiting = store::waiting_runs(db).await?.len();
    let mut work = Vec::new();
    match live {
        0 => {}
        1 => work.push(
            "1 class fine-tuning run is training. It keeps running until it finishes or reaches its time limit."
                .to_owned(),
        ),
        many => work.push(format!(
            "{many} class fine-tuning runs are training. They keep running until they finish or reach their time limit."
        )),
    }
    match waiting {
        0 => {}
        1 => work.push(
            "1 class run is waiting for a GPU. It waits until fine-tuning is back on.".to_owned(),
        ),
        many => work.push(format!(
            "{many} class runs are waiting for a GPU. They wait until fine-tuning is back on."
        )),
    }
    Ok(work)
}

async fn open_windows_for(
    state: &PluginState,
    trainer: &Trainer,
    caller: &Caller,
) -> Vec<LabWindowView> {
    let batches = within(
        trainer
            .roster
            .batches_of(PersonId::from_uuid(caller.user().as_uuid())),
    )
    .await;
    let found = match batches {
        Ok(batches) => windows::open_now(state, trainer, &batches).await,
        Err(error) => Err(error),
    };
    found.unwrap_or_else(|error| {
        tracing::warn!(%error, "the open lab windows of a student could not be read");
        Vec::new()
    })
}

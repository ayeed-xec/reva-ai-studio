use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::time::Duration;

use studio_compute::labels::Labels;
use studio_compute::names::{LabelKey, LabelValue, WorkloadName};
use studio_compute::workload::{GpuRequest, WorkloadKind, WorkloadSpec};
use studio_plugin::UserId;
use studio_ports::value::InvalidValue;

use crate::class::config::ClassPool;
use crate::class::dataset;
use crate::class::estimate::Recipe;
use crate::config::Settings;
use crate::job::{RUN_LABEL, USER_LABEL};
use crate::run::RunId;
use crate::template::{BaseModel, Template};

pub(crate) const CLASS_GPU_LABEL: &str = "studio.reva.edu.in/class-gpu";
const RUNNER_PREFIX: &str = "finetune-class-gpu-";
const DATASET_FILE: &str = "dataset.jsonl";
const HUGGING_FACE_HOME: &str = "HF_HOME";
const HANDLE_MEMORY_MIB: NonZeroU32 = match NonZeroU32::new(256) {
    Some(memory) => memory,
    None => NonZeroU32::MIN,
};
const EFFECTIVE_BATCH: u32 = 16;
const HANDLE_GRACE_MINUTES: u64 = 15;

pub(crate) struct ClassPlan<'a> {
    pub(crate) run: RunId,
    pub(crate) owner: UserId,
    pub(crate) slice: u16,
    pub(crate) model: &'a BaseModel,
    pub(crate) recipe: Recipe,
    pub(crate) epochs: u32,
    pub(crate) reserved_mib: u32,
    pub(crate) minutes: u32,
    pub(crate) dataset: &'a str,
}

pub(crate) fn runner_name(slice: u16) -> Result<WorkloadName, InvalidValue> {
    WorkloadName::new(format!("{RUNNER_PREFIX}{slice}"))
}

pub(crate) fn runner(
    settings: &Settings,
    class: &ClassPool,
    slice: u16,
) -> Result<WorkloadSpec, InvalidValue> {
    let mut command = class.runner_command.clone();
    command.extend([
        "serve".to_owned(),
        "--inbox".to_owned(),
        inbox(settings, slice),
        "--budget-mib".to_owned(),
        class.budget_mib.to_string(),
        "--prefetch".to_owned(),
    ]);
    command.extend(class.models.iter().map(|model| model.name.to_string()));
    Ok(WorkloadSpec {
        namespace: settings.namespace.clone(),
        name: runner_name(slice)?,
        kind: WorkloadKind::Session,
        image: settings.image.clone(),
        command,
        labels: labelled(&[(CLASS_GPU_LABEL, slice.to_string())])?,
        gpu: Some(GpuRequest {
            resource: class.resource.clone(),
            count: NonZeroU32::MIN,
        }),
        pinned_node: Some(class.node.clone()),
        memory_mib: class.runner_memory_mib,
        env: BTreeMap::from([(HUGGING_FACE_HOME.to_owned(), hugging_face_home(settings))]),
        volumes: settings.artefacts.iter().cloned().collect(),
        deadline: None,
    })
}

pub(crate) fn handle(
    plan: &ClassPlan<'_>,
    settings: &Settings,
    class: &ClassPool,
) -> Result<WorkloadSpec, InvalidValue> {
    let output = plan.run.output(&settings.artefact_root);
    let minutes = plan.minutes.to_string();
    let mut command = class.runner_command.clone();
    command.extend(
        [
            "submit",
            "--inbox",
            &inbox(settings, plan.slice),
            "--run",
            &plan.run.to_string(),
            "--minutes",
            &minutes,
            "--output",
            &output,
            "--",
        ]
        .map(str::to_owned),
    );
    command.extend(trainer_arguments(plan, class, &output));
    Ok(WorkloadSpec {
        namespace: settings.namespace.clone(),
        name: plan.run.workload_name()?,
        kind: WorkloadKind::BatchJob,
        image: settings.image.clone(),
        command,
        labels: labelled(&[
            (CLASS_GPU_LABEL, plan.slice.to_string()),
            (RUN_LABEL, plan.run.to_string()),
            (USER_LABEL, plan.owner.as_uuid().to_string()),
        ])?,
        gpu: None,
        pinned_node: Some(class.node.clone()),
        memory_mib: HANDLE_MEMORY_MIB,
        env: dataset::as_environment(plan.dataset),
        volumes: settings.artefacts.iter().cloned().collect(),
        deadline: Some(Duration::from_secs(
            (u64::from(plan.minutes) + HANDLE_GRACE_MINUTES) * 60,
        )),
    })
}

fn trainer_arguments(plan: &ClassPlan<'_>, class: &ClassPool, output: &str) -> Vec<String> {
    let recipe = &plan.recipe;
    let accumulation = EFFECTIVE_BATCH.div_ceil(recipe.micro_batch.max(1));
    [
        ("--template", Template::Qlora.id().to_owned()),
        ("--base-model", plan.model.name.to_string()),
        ("--dataset", DATASET_FILE.to_owned()),
        ("--dataset-root", output.to_owned()),
        ("--lora-rank", recipe.lora_rank.to_string()),
        ("--epochs", plan.epochs.to_string()),
        ("--output", output.to_owned()),
        ("--recipe", "student".to_owned()),
        ("--seq-len", recipe.seq_len.to_string()),
        ("--micro-batch", recipe.micro_batch.to_string()),
        ("--grad-accum", accumulation.to_string()),
        ("--max-steps", class.max_steps.to_string()),
        ("--minutes", plan.minutes.to_string()),
        ("--memory-cap-mib", plan.reserved_mib.to_string()),
    ]
    .into_iter()
    .flat_map(|(flag, value)| [flag.to_owned(), value])
    .collect()
}

fn inbox(settings: &Settings, slice: u16) -> String {
    format!("{}/class/gpu-{slice}", settings.artefact_root)
}

fn hugging_face_home(settings: &Settings) -> String {
    format!("{}/hf-cache", settings.artefact_root)
}

fn labelled(pairs: &[(&str, String)]) -> Result<Labels, InvalidValue> {
    pairs
        .iter()
        .try_fold(Labels::new(), |labels, (key, value)| {
            Ok(labels.with(LabelKey::new(*key)?, LabelValue::new(value.clone())?))
        })
}

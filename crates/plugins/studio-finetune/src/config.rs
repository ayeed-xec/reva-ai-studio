use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU16, NonZeroU32};

use serde::Deserialize;
use studio_compute::names::{ClaimName, ImageRef, Namespace};
use studio_compute::workload::ClaimMount;
use studio_ports::gpu::NodeName;
use studio_ports::value::InvalidValue;

use crate::aidaptiv::config::{AidaptivConfig, AidaptivError, AidaptivSettings};
use crate::class::config::ClassPool;
use crate::template::{BaseModel, ModelName};

pub(crate) const DATASET_ROOT: &str = "/data/datasets";
pub(crate) const MODEL_ROOT: &str = "/data/models";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinetuneConfig {
    pub namespace: String,
    pub trainer_image: String,
    pub trainer_command: Vec<String>,
    pub artefact_root: String,
    pub memory_mib: NonZeroU32,
    pub models: Vec<ModelConfig>,
    #[serde(default)]
    pub artefact_claim: Option<String>,
    #[serde(default)]
    pub datasets_claim: Option<String>,
    #[serde(default)]
    pub models_claim: Option<String>,
    #[serde(default)]
    pub data_node: Option<String>,
    #[serde(default)]
    pub student_pool: Option<StudentPoolConfig>,
    #[serde(default)]
    pub aidaptiv: Option<AidaptivConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelConfig {
    pub id: String,
    pub label: String,
    pub parameters_millions: NonZeroU32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudentPoolConfig {
    pub node: String,
    pub slice_resource: String,
    pub slices: NonZeroU16,
    pub slice_memory_gib: NonZeroU32,
    pub budget_gib: NonZeroU32,
    pub runs_per_slice: NonZeroU32,
    pub run_minutes: NonZeroU32,
    pub max_steps: NonZeroU32,
    pub daily_minutes: NonZeroU32,
    pub runner_command: Vec<String>,
    pub runner_memory_mib: NonZeroU32,
    pub dataset_max_kib: NonZeroU32,
    pub utc_offset: String,
    pub models: Vec<String>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ClassPoolError {
    #[error("finetune.student_pool.{field}: {source}")]
    Invalid {
        field: &'static str,
        source: InvalidValue,
    },
    #[error(
        "finetune.student_pool needs finetune.artefact_claim, the shared folder class runs read and write"
    )]
    NoArtefactClaim,
    #[error("finetune.student_pool.runner_command must name the program that runs class runs")]
    EmptyRunnerCommand,
    #[error(
        "finetune.student_pool.budget_gib ({budget}) must fit inside slice_memory_gib ({slice})"
    )]
    BudgetAboveSlice { budget: u32, slice: u32 },
    #[error("finetune.student_pool.dataset_max_kib must be at most {limit}")]
    DatasetLimit { limit: u32 },
    #[error("finetune.student_pool.utc_offset {0:?} must be written like +05:30")]
    Offset(String),
    #[error("finetune.student_pool.models must list at least one model from finetune.models")]
    NoModels,
    #[error("finetune.student_pool.models lists `{0}`, which finetune.models does not")]
    UnknownModel(String),
    #[error(
        "finetune.student_pool.models lists `{model}` with {parameters_millions} million parameters; class runs take models of up to {limit} million"
    )]
    ModelTooLarge {
        model: String,
        parameters_millions: u32,
        limit: u32,
    },
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub(crate) namespace: Namespace,
    pub(crate) image: ImageRef,
    pub(crate) command: Vec<String>,
    pub(crate) artefact_root: String,
    pub(crate) memory_mib: NonZeroU32,
    pub(crate) models: Vec<BaseModel>,
    pub(crate) artefacts: Option<ClaimMount>,
    pub(crate) data: Vec<ClaimMount>,
    pub(crate) data_node: Option<NodeName>,
    pub(crate) data_env: BTreeMap<String, String>,
    pub(crate) class: Option<ClassPool>,
    pub(crate) aidaptiv: Option<AidaptivSettings>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    #[error("finetune.{field}: {source}")]
    Invalid {
        field: &'static str,
        source: InvalidValue,
    },
    #[error("finetune.trainer_command must name the program that starts training")]
    EmptyCommand,
    #[error("finetune.artefact_root must name where runs write their adapters and checkpoints")]
    EmptyArtefactRoot,
    #[error(
        "finetune.artefact_root must be an absolute folder such as /artefacts/finetune when artefact_claim is set"
    )]
    RelativeArtefactRoot,
    #[error("finetune.models must list at least one base model")]
    NoModels,
    #[error("finetune.models lists `{0}` more than once")]
    DuplicateModel(String),
    #[error(transparent)]
    Class(#[from] ClassPoolError),
    #[error(transparent)]
    Aidaptiv(#[from] AidaptivError),
}

impl TryFrom<FinetuneConfig> for Settings {
    type Error = SettingsError;

    fn try_from(config: FinetuneConfig) -> Result<Self, Self::Error> {
        let invalid = |field| move |source| SettingsError::Invalid { field, source };
        if config.trainer_command.is_empty() {
            return Err(SettingsError::EmptyCommand);
        }
        let artefact_root = config.artefact_root.trim_end_matches('/').to_owned();
        if artefact_root.is_empty() {
            return Err(SettingsError::EmptyArtefactRoot);
        }
        if config.artefact_claim.is_some() && !artefact_root.starts_with('/') {
            return Err(SettingsError::RelativeArtefactRoot);
        }
        let mount = |field, claim: Option<String>, mount_path: &str, read_only| {
            claim
                .map(|claim| {
                    Ok::<_, SettingsError>(ClaimMount {
                        claim: ClaimName::new(claim).map_err(invalid(field))?,
                        mount_path: mount_path.to_owned(),
                        sub_path: None,
                        read_only,
                    })
                })
                .transpose()
        };
        let models = mount("models_claim", config.models_claim, MODEL_ROOT, true)?;
        let data_env = if models.is_some() {
            BTreeMap::from([
                ("HF_HUB_OFFLINE".to_owned(), "1".to_owned()),
                ("HF_HUB_CACHE".to_owned(), MODEL_ROOT.to_owned()),
            ])
        } else {
            BTreeMap::new()
        };
        let artefacts = mount(
            "artefact_claim",
            config.artefact_claim,
            &artefact_root,
            false,
        )?;
        let data: Vec<ClaimMount> = [
            mount("datasets_claim", config.datasets_claim, DATASET_ROOT, true)?,
            models,
        ]
        .into_iter()
        .flatten()
        .collect();
        let data_node = config
            .data_node
            .map(NodeName::new)
            .transpose()
            .map_err(invalid("data_node"))?;
        let models = catalogue(config.models)?;
        let class = config
            .student_pool
            .map(|pool| ClassPool::new(pool, &models, artefacts.is_some()))
            .transpose()?;
        let aidaptiv = config
            .aidaptiv
            .filter(|aidaptiv| aidaptiv.enabled)
            .map(|aidaptiv| AidaptivSettings::new(aidaptiv, artefacts.as_ref(), &data))
            .transpose()?;
        Ok(Self {
            namespace: Namespace::new(config.namespace).map_err(invalid("namespace"))?,
            image: ImageRef::new(config.trainer_image).map_err(invalid("trainer_image"))?,
            command: config.trainer_command,
            artefact_root,
            memory_mib: config.memory_mib,
            models,
            artefacts,
            data,
            data_node,
            data_env,
            class,
            aidaptiv,
        })
    }
}

impl Settings {
    pub(crate) fn mounts_on(&self, node: &NodeName) -> (Vec<ClaimMount>, BTreeMap<String, String>) {
        let reaches_data = self.data_node.as_ref().is_none_or(|data| data == node);
        let data = self.data.iter().filter(|_| reaches_data);
        let volumes = self.artefacts.iter().chain(data).cloned().collect();
        let env = if reaches_data {
            self.data_env.clone()
        } else {
            BTreeMap::new()
        };
        (volumes, env)
    }

    pub(crate) fn model(&self, name: &str) -> Option<&BaseModel> {
        self.models.iter().find(|model| model.name.as_str() == name)
    }
}

fn catalogue(models: Vec<ModelConfig>) -> Result<Vec<BaseModel>, SettingsError> {
    if models.is_empty() {
        return Err(SettingsError::NoModels);
    }
    let mut seen = BTreeSet::new();
    models
        .into_iter()
        .map(|model| {
            if !seen.insert(model.id.clone()) {
                return Err(SettingsError::DuplicateModel(model.id));
            }
            Ok(BaseModel {
                name: ModelName::new(model.id).map_err(|source| SettingsError::Invalid {
                    field: "models.id",
                    source,
                })?,
                label: model.label,
                parameters_millions: model.parameters_millions,
            })
        })
        .collect()
}

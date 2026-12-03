use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

use serde::Deserialize;
use studio_compute::names::{ClaimName, ImageRef, Namespace};
use studio_compute::workload::ClaimMount;
use studio_ports::gpu::NodeName;
use studio_ports::value::InvalidValue;

use crate::template::{BaseModel, ModelName};

const DATASET_ROOT: &str = "/data/datasets";
const MODEL_ROOT: &str = "/data/models";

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
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelConfig {
    pub id: String,
    pub label: String,
    pub parameters_millions: NonZeroU32,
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
                    Ok(ClaimMount {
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
        let data = [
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
        Ok(Self {
            namespace: Namespace::new(config.namespace).map_err(invalid("namespace"))?,
            image: ImageRef::new(config.trainer_image).map_err(invalid("trainer_image"))?,
            command: config.trainer_command,
            artefact_root,
            memory_mib: config.memory_mib,
            models: catalogue(config.models)?,
            artefacts,
            data,
            data_node,
            data_env,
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

use std::collections::BTreeSet;
use std::num::NonZeroU32;

use serde::Deserialize;
use studio_compute::names::{ImageRef, Namespace};
use studio_ports::value::InvalidValue;

use crate::template::{BaseModel, ModelName};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinetuneConfig {
    pub namespace: String,
    pub trainer_image: String,
    pub trainer_command: Vec<String>,
    pub artefact_root: String,
    pub memory_mib: NonZeroU32,
    pub models: Vec<ModelConfig>,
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
        Ok(Self {
            namespace: Namespace::new(config.namespace).map_err(invalid("namespace"))?,
            image: ImageRef::new(config.trainer_image).map_err(invalid("trainer_image"))?,
            command: config.trainer_command,
            artefact_root,
            memory_mib: config.memory_mib,
            models: catalogue(config.models)?,
        })
    }
}

impl Settings {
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

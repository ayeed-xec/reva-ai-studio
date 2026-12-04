use std::num::{NonZeroU16, NonZeroU32};

use serde::Deserialize;
use studio_compute::names::{ImageRef, LabelKey, LabelValue, ResourceName};
use studio_compute::workload::ClaimMount;
use studio_ports::value::InvalidValue;

use crate::config::{DATASET_ROOT, MODEL_ROOT};

const DEVICE_CHECKPOINT: &str = "/var/lib/kubelet/device-plugins/kubelet_internal_checkpoint";
const PROGRAM: &str = "/usr/bin/miphiai";
const MOST_HOURS: u32 = 168;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AidaptivConfig {
    #[serde(default)]
    pub enabled: bool,
    pub image: String,
    pub local_queue: String,
    pub gpu_resource: String,
    pub node_selector: String,
    pub memory_mib: NonZeroU32,
    pub max_hours: NonZeroU32,
    pub slice_memory_gib: NonZeroU32,
    #[serde(default = "device_checkpoint")]
    pub device_checkpoint: String,
    #[serde(default = "program")]
    pub program: String,
    #[serde(default)]
    pub training: TrainingConfig,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct TrainingConfig {
    pub precision_mode: String,
    pub weight_file_format: String,
    pub lr_scheduler: String,
    pub learning_rate: f64,
    pub master_port: NonZeroU16,
    pub per_device_batch_size: NonZeroU32,
    pub total_batch_size: NonZeroU32,
    pub lora_target_modules: Vec<String>,
}

impl Default for TrainingConfig {
    fn default() -> Self {
        Self {
            precision_mode: "bf16".to_owned(),
            weight_file_format: "safetensors".to_owned(),
            lr_scheduler: "cosine".to_owned(),
            learning_rate: 1e-4,
            master_port: NonZeroU16::new(29_500).unwrap_or(NonZeroU16::MIN),
            per_device_batch_size: NonZeroU32::MIN,
            total_batch_size: NonZeroU32::new(8).unwrap_or(NonZeroU32::MIN),
            lora_target_modules: ["q_proj", "k_proj", "v_proj", "o_proj"]
                .map(str::to_owned)
                .to_vec(),
        }
    }
}

fn device_checkpoint() -> String {
    DEVICE_CHECKPOINT.to_owned()
}

fn program() -> String {
    PROGRAM.to_owned()
}

#[derive(Clone, Debug)]
pub(crate) struct AidaptivSettings {
    pub(crate) image: ImageRef,
    pub(crate) local_queue: LabelValue,
    pub(crate) gpu_resource: ResourceName,
    pub(crate) node_selector: (LabelKey, LabelValue),
    pub(crate) memory_mib: NonZeroU32,
    pub(crate) max_hours: NonZeroU32,
    pub(crate) slice_memory_gib: NonZeroU32,
    pub(crate) device_checkpoint: String,
    pub(crate) program: String,
    pub(crate) training: TrainingConfig,
    pub(crate) mounts: Vec<ClaimMount>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum AidaptivError {
    #[error("finetune.aidaptiv.{field}: {source}")]
    Invalid {
        field: &'static str,
        source: InvalidValue,
    },
    #[error(
        "finetune.aidaptiv.node_selector must be written as label=value, such as reva.miphi.ai/workload=researcher"
    )]
    NodeSelector,
    #[error(
        "finetune.aidaptiv.{0} must be an absolute path of plain letters, digits, '/', '-', '_' and '.'"
    )]
    Path(&'static str),
    #[error("finetune.aidaptiv.max_hours must be at most {MOST_HOURS}")]
    TooLong,
    #[error(
        "finetune.aidaptiv.training.{0} may hold only letters, digits, '_', '-' and '.', up to 64 characters"
    )]
    Word(&'static str),
    #[error("finetune.aidaptiv.training.learning_rate must be above 0 and below 1")]
    LearningRate,
    #[error(
        "finetune.aidaptiv needs finetune.artefact_claim, finetune.datasets_claim and finetune.models_claim, the shared folders aiDAPTIV runs read and write"
    )]
    NoSharedFolders,
}

impl AidaptivSettings {
    pub(crate) fn new(
        config: AidaptivConfig,
        artefacts: Option<&ClaimMount>,
        data: &[ClaimMount],
    ) -> Result<Self, AidaptivError> {
        let invalid = |field| move |source| AidaptivError::Invalid { field, source };
        let reaches = |root: &str| data.iter().any(|mount| mount.mount_path == root);
        let artefacts = artefacts
            .filter(|_| reaches(DATASET_ROOT) && reaches(MODEL_ROOT))
            .ok_or(AidaptivError::NoSharedFolders)?;
        let (key, value) = config
            .node_selector
            .split_once('=')
            .ok_or(AidaptivError::NodeSelector)?;
        if config.max_hours.get() > MOST_HOURS {
            return Err(AidaptivError::TooLong);
        }
        for (field, path) in [
            ("device_checkpoint", &config.device_checkpoint),
            ("program", &config.program),
        ] {
            if !is_plain_path(path) {
                return Err(AidaptivError::Path(field));
            }
        }
        check_training(&config.training)?;
        Ok(Self {
            image: ImageRef::new(config.image).map_err(invalid("image"))?,
            local_queue: LabelValue::new(config.local_queue).map_err(invalid("local_queue"))?,
            gpu_resource: ResourceName::new(config.gpu_resource)
                .map_err(invalid("gpu_resource"))?,
            node_selector: (
                LabelKey::new(key.trim()).map_err(invalid("node_selector"))?,
                LabelValue::new(value.trim()).map_err(invalid("node_selector"))?,
            ),
            memory_mib: config.memory_mib,
            max_hours: config.max_hours,
            slice_memory_gib: config.slice_memory_gib,
            device_checkpoint: config.device_checkpoint,
            program: config.program,
            training: config.training,
            mounts: std::iter::once(artefacts).chain(data).cloned().collect(),
        })
    }
}

fn check_training(training: &TrainingConfig) -> Result<(), AidaptivError> {
    for (field, word) in [
        ("precision_mode", &training.precision_mode),
        ("weight_file_format", &training.weight_file_format),
        ("lr_scheduler", &training.lr_scheduler),
    ] {
        if !is_word(word) {
            return Err(AidaptivError::Word(field));
        }
    }
    if training.lora_target_modules.is_empty()
        || !training
            .lora_target_modules
            .iter()
            .all(|module| is_word(module))
    {
        return Err(AidaptivError::Word("lora_target_modules"));
    }
    if !(training.learning_rate > 0.0 && training.learning_rate < 1.0) {
        return Err(AidaptivError::LearningRate);
    }
    Ok(())
}

pub(crate) fn is_word(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_-.".contains(&byte))
}

fn is_plain_path(value: &str) -> bool {
    value.starts_with('/')
        && !value.contains("..")
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/_-.".contains(&byte))
}

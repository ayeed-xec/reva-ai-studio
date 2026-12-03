use std::num::NonZeroU32;

use serde::Deserialize;
use studio_compute::labels::Labels;
use studio_compute::names::{ClaimName, ImageRef, LabelKey, LabelValue, Namespace, ResourceName};
use studio_ports::value::InvalidValue;
use time::UtcOffset;

const QUEUE_LABEL: &str = "kueue.x-k8s.io/queue-name";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueConfig {
    pub namespace: String,
    pub local_queue: String,
    pub gpu_resource: String,
    pub pool_shares: NonZeroU32,
    pub memory_mib: NonZeroU32,
    pub checkpoint_root: String,
    pub checkpoint_claim: String,
    pub max_run_hours: NonZeroU32,
    pub utc_offset: String,
    pub images: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub(crate) namespace: Namespace,
    pub(crate) queue_labels: Labels,
    pub(crate) gpu_resource: ResourceName,
    pub(crate) pool_shares: NonZeroU32,
    pub(crate) memory_mib: NonZeroU32,
    pub(crate) checkpoint_root: String,
    pub(crate) checkpoint_claim: ClaimName,
    pub(crate) max_run_hours: NonZeroU32,
    pub(crate) offset: UtcOffset,
    pub(crate) images: Vec<ImageRef>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    #[error("queue.{field}: {source}")]
    Invalid {
        field: &'static str,
        source: InvalidValue,
    },
    #[error("queue.checkpoint_root must be an absolute folder such as /checkpoints")]
    CheckpointRoot,
    #[error("queue.utc_offset {0:?} must be written like +05:30")]
    Offset(String),
    #[error("queue.images must list at least one container image researchers may run")]
    NoImages,
}

impl TryFrom<QueueConfig> for Settings {
    type Error = SettingsError;

    fn try_from(config: QueueConfig) -> Result<Self, Self::Error> {
        let invalid = |field| move |source| SettingsError::Invalid { field, source };
        let checkpoint_root = config.checkpoint_root.trim_end_matches('/').to_owned();
        if !checkpoint_root.starts_with('/') {
            return Err(SettingsError::CheckpointRoot);
        }
        if config.images.is_empty() {
            return Err(SettingsError::NoImages);
        }
        Ok(Self {
            namespace: Namespace::new(config.namespace).map_err(invalid("namespace"))?,
            queue_labels: Labels::new().with(
                LabelKey::new(QUEUE_LABEL).map_err(invalid("local_queue"))?,
                LabelValue::new(config.local_queue).map_err(invalid("local_queue"))?,
            ),
            gpu_resource: ResourceName::new(config.gpu_resource)
                .map_err(invalid("gpu_resource"))?,
            pool_shares: config.pool_shares,
            memory_mib: config.memory_mib,
            checkpoint_root,
            checkpoint_claim: ClaimName::new(config.checkpoint_claim)
                .map_err(invalid("checkpoint_claim"))?,
            max_run_hours: config.max_run_hours,
            offset: parse_offset(&config.utc_offset)
                .ok_or(SettingsError::Offset(config.utc_offset))?,
            images: config
                .images
                .into_iter()
                .map(ImageRef::new)
                .collect::<Result<_, _>>()
                .map_err(invalid("images"))?,
        })
    }
}

impl Settings {
    pub(crate) fn image(&self, name: &str) -> Option<&ImageRef> {
        self.images.iter().find(|image| image.as_str() == name)
    }
}

fn parse_offset(text: &str) -> Option<UtcOffset> {
    let format = time::format_description::parse_borrowed::<2>(
        "[offset_hour sign:mandatory]:[offset_minute]",
    )
    .ok()?;
    UtcOffset::parse(text, &format).ok()
}

use std::num::{NonZeroU16, NonZeroU32};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use studio_compute::names::{ClaimName, ImageRef, Namespace};
use studio_ports::gpu::NodeName;
use studio_ports::value::InvalidValue;
use url::Url;

const HUB_URL: &str = "https://huggingface.co";
const SERVING_ROOT: &str = "/data/models";
const ENGINE_PORT: u16 = 8000;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelsConfig {
    pub root: PathBuf,
    pub claim: String,
    pub namespace: String,
    pub engine_image: String,
    #[serde(default = "engine_command")]
    pub engine_command: Vec<String>,
    #[serde(default = "engine_memory")]
    pub engine_memory_mib: NonZeroU32,
    #[serde(default = "engine_port")]
    pub engine_port: NonZeroU16,
    pub copy_image: String,
    #[serde(default = "copy_memory")]
    pub copy_memory_mib: NonZeroU32,
    #[serde(default)]
    pub hub_url: Option<Url>,
    #[serde(default = "quota_gib")]
    pub quota_gib: NonZeroU32,
    #[serde(default = "max_model_gib")]
    pub max_model_gib: NonZeroU32,
    #[serde(default = "share_gib")]
    pub share_gib: NonZeroU32,
    #[serde(default)]
    pub publish: Vec<PublishConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublishConfig {
    pub tier: String,
    pub node: String,
    pub claim: String,
    #[serde(default)]
    pub serving_root: Option<String>,
    #[serde(default)]
    pub gpu_gib: Option<NonZeroU32>,
}

fn engine_command() -> Vec<String> {
    vec!["vllm".to_owned(), "serve".to_owned()]
}

fn engine_memory() -> NonZeroU32 {
    NonZeroU32::MIN.saturating_add(32_767)
}

fn copy_memory() -> NonZeroU32 {
    NonZeroU32::MIN.saturating_add(511)
}

fn engine_port() -> NonZeroU16 {
    NonZeroU16::new(ENGINE_PORT).unwrap_or(NonZeroU16::MIN)
}

fn quota_gib() -> NonZeroU32 {
    NonZeroU32::MIN.saturating_add(199)
}

fn share_gib() -> NonZeroU32 {
    NonZeroU32::MIN.saturating_add(39)
}

fn max_model_gib() -> NonZeroU32 {
    NonZeroU32::MIN.saturating_add(59)
}

#[derive(Clone, Debug)]
pub struct PublishTarget {
    pub(crate) tier: String,
    pub(crate) node: NodeName,
    pub(crate) claim: ClaimName,
    pub(crate) serving_root: String,
    pub(crate) gpu_gib: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub(crate) root: PathBuf,
    pub(crate) claim: ClaimName,
    pub(crate) namespace: Namespace,
    pub(crate) engine_image: ImageRef,
    pub(crate) engine_command: Vec<String>,
    pub(crate) engine_memory_mib: NonZeroU32,
    pub(crate) engine_port: u16,
    pub(crate) copy_image: ImageRef,
    pub(crate) copy_memory_mib: NonZeroU32,
    pub(crate) hub: Url,
    pub(crate) quota_gib: u32,
    pub(crate) max_model_gib: u32,
    pub(crate) share_gib: u32,
    pub(crate) publish: Vec<PublishTarget>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    #[error("models.root must be an absolute folder, such as /var/lib/reva-studio/models")]
    RelativeRoot,
    #[error("models.{field}: {source}")]
    Invalid {
        field: &'static str,
        source: InvalidValue,
    },
    #[error(
        "models.engine_command must name the program that serves a model, such as [\"vllm\", \"serve\"]"
    )]
    EmptyCommand,
    #[error("models.hub_url {0:?} is not an address")]
    Hub(String),
    #[error("models.publish names the tier {0} twice")]
    DuplicateTier(String),
    #[error("models.publish serving_root {0:?} must be an absolute folder such as /data/models")]
    ServingRoot(String),
    #[error("models.max_model_gib ({largest}) must not be more than quota_gib ({quota})")]
    Limits { largest: u32, quota: u32 },
}

impl TryFrom<ModelsConfig> for Settings {
    type Error = SettingsError;

    fn try_from(config: ModelsConfig) -> Result<Self, Self::Error> {
        let invalid = |field| move |source| SettingsError::Invalid { field, source };
        if !config.root.is_absolute() {
            return Err(SettingsError::RelativeRoot);
        }
        if config.engine_command.is_empty() {
            return Err(SettingsError::EmptyCommand);
        }
        if config.max_model_gib > config.quota_gib {
            return Err(SettingsError::Limits {
                largest: config.max_model_gib.get(),
                quota: config.quota_gib.get(),
            });
        }
        let hub = match config.hub_url {
            Some(url) => url,
            None => Url::parse(HUB_URL).map_err(|_| SettingsError::Hub(HUB_URL.to_owned()))?,
        };
        let mut publish: Vec<PublishTarget> = Vec::new();
        for target in config.publish {
            if publish.iter().any(|known| known.tier == target.tier) {
                return Err(SettingsError::DuplicateTier(target.tier));
            }
            let serving_root = target
                .serving_root
                .unwrap_or_else(|| SERVING_ROOT.to_owned())
                .trim_end_matches('/')
                .to_owned();
            if !serving_root.starts_with('/') {
                return Err(SettingsError::ServingRoot(serving_root));
            }
            publish.push(PublishTarget {
                node: NodeName::new(target.node).map_err(invalid("publish.node"))?,
                claim: ClaimName::new(target.claim).map_err(invalid("publish.claim"))?,
                tier: target.tier,
                serving_root,
                gpu_gib: target.gpu_gib.map(NonZeroU32::get),
            });
        }
        Ok(Self {
            root: config.root,
            claim: ClaimName::new(config.claim).map_err(invalid("claim"))?,
            namespace: Namespace::new(config.namespace).map_err(invalid("namespace"))?,
            engine_image: ImageRef::new(config.engine_image).map_err(invalid("engine_image"))?,
            engine_command: config.engine_command,
            engine_memory_mib: config.engine_memory_mib,
            engine_port: config.engine_port.get(),
            copy_image: ImageRef::new(config.copy_image).map_err(invalid("copy_image"))?,
            copy_memory_mib: config.copy_memory_mib,
            hub,
            quota_gib: config.quota_gib.get(),
            max_model_gib: config.max_model_gib.get(),
            share_gib: config.share_gib.get(),
            publish,
        })
    }
}

impl Settings {
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn target(&self, tier: &str) -> Option<&PublishTarget> {
        self.publish.iter().find(|target| target.tier == tier)
    }
}

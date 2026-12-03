use std::num::NonZeroU32;
use std::path::PathBuf;

use serde::Deserialize;
use url::Url;

const GIB: u64 = 1_024 * 1_024 * 1_024;
const LOGIN_URL: &str = "https://login.microsoftonline.com";
const GRAPH_URL: &str = "https://graph.microsoft.com/v1.0";
const CLAIM_LIMIT: usize = 253;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatasetsConfig {
    pub root: PathBuf,
    #[serde(default)]
    pub claim: Option<String>,
    #[serde(default = "student_gib")]
    pub student_quota_gib: NonZeroU32,
    #[serde(default = "researcher_gib")]
    pub researcher_quota_gib: NonZeroU32,
    #[serde(default = "file_gib")]
    pub max_file_gib: NonZeroU32,
    #[serde(default)]
    pub onedrive: Option<OneDriveConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OneDriveConfig {
    #[serde(default)]
    pub login_url: Option<Url>,
    #[serde(default)]
    pub graph_url: Option<Url>,
}

fn student_gib() -> NonZeroU32 {
    NonZeroU32::MIN.saturating_add(1)
}

fn researcher_gib() -> NonZeroU32 {
    NonZeroU32::MIN.saturating_add(49)
}

fn file_gib() -> NonZeroU32 {
    NonZeroU32::MIN.saturating_add(9)
}

#[derive(Clone, Debug)]
pub struct OneDriveEndpoints {
    pub login: Url,
    pub graph: Url,
}

impl OneDriveEndpoints {
    fn from_config(config: OneDriveConfig) -> Result<Self, SettingsError> {
        let or_default = |url: Option<Url>, default: &str| match url {
            Some(url) => Ok(url),
            None => Url::parse(default).map_err(|_| SettingsError::Endpoint(default.to_owned())),
        };
        Ok(Self {
            login: or_default(config.login_url, LOGIN_URL)?,
            graph: or_default(config.graph_url, GRAPH_URL)?,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub(crate) root: PathBuf,
    pub(crate) claim: Option<String>,
    pub(crate) student_gib: u32,
    pub(crate) researcher_gib: u32,
    pub(crate) max_file_bytes: u64,
    pub(crate) onedrive: Option<OneDriveEndpoints>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    #[error("datasets.root must be an absolute folder, such as /var/lib/reva-studio/datasets")]
    RelativeRoot,
    #[error(
        "datasets.claim {0:?} is not a claim name: use lowercase letters, digits and '-', such as studio-datasets"
    )]
    Claim(String),
    #[error(
        "datasets.student_quota_gib ({student}) must not be more than researcher_quota_gib ({researcher})"
    )]
    Quotas { student: u32, researcher: u32 },
    #[error("datasets.onedrive: {0} is not an address")]
    Endpoint(String),
}

impl TryFrom<DatasetsConfig> for Settings {
    type Error = SettingsError;

    fn try_from(config: DatasetsConfig) -> Result<Self, Self::Error> {
        if !config.root.is_absolute() {
            return Err(SettingsError::RelativeRoot);
        }
        if let Some(claim) = &config.claim
            && !is_claim_name(claim)
        {
            return Err(SettingsError::Claim(claim.clone()));
        }
        let (student, researcher) = (
            config.student_quota_gib.get(),
            config.researcher_quota_gib.get(),
        );
        if student > researcher {
            return Err(SettingsError::Quotas {
                student,
                researcher,
            });
        }
        Ok(Self {
            root: config.root,
            claim: config.claim,
            student_gib: student,
            researcher_gib: researcher,
            max_file_bytes: u64::from(config.max_file_gib.get()) * GIB,
            onedrive: config
                .onedrive
                .map(OneDriveEndpoints::from_config)
                .transpose()?,
        })
    }
}

impl Settings {
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    pub fn claim(&self) -> Option<&str> {
        self.claim.as_deref()
    }
}

pub(crate) fn gib_bytes(gib: u32) -> u64 {
    u64::from(gib) * GIB
}

fn is_claim_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= CLAIM_LIMIT
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        && bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
}

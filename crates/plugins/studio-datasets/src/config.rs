use std::num::NonZeroU32;
use std::path::PathBuf;

use serde::Deserialize;
use studio_compute::names::{ImageRef, Namespace};
use studio_ports::gpu::NodeName;
use url::Url;

const GIB: u64 = 1_024 * 1_024 * 1_024;
const LOGIN_URL: &str = "https://login.microsoftonline.com";
const GRAPH_URL: &str = "https://graph.microsoft.com/v1.0";
const CLAIM_LIMIT: usize = 253;
const CLAIM: &str = "studio-datasets";
const AIDAPTIV_CLAIM: &str = "finetune-datasets";
const AIDAPTIV_NODE: &str = "worker-1";
const NAMESPACE: &str = "reva-finetune";
pub const HELPER_IMAGE: &str = "ghcr.io/ayeed-xec/reva-helper:0.2.0@sha256:3d6aa1786063e33e10db33324ab3cc97e8c6fefc3cef9ef940eb1753797cdbf3";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatasetsConfig {
    pub root: PathBuf,
    #[serde(default)]
    pub claim: Option<String>,
    #[serde(default)]
    pub aidaptiv_claim: Option<String>,
    #[serde(default = "aidaptiv_node")]
    pub aidaptiv_node: String,
    #[serde(default = "namespace")]
    pub namespace: String,
    #[serde(default = "helper_image")]
    pub helper_image: String,
    #[serde(default = "student_gib")]
    pub student_quota_gib: NonZeroU32,
    #[serde(default = "researcher_gib")]
    pub researcher_quota_gib: NonZeroU32,
    #[serde(default = "file_gib")]
    pub max_file_gib: NonZeroU32,
    #[serde(default)]
    pub onedrive: Option<OneDriveConfig>,
    #[serde(default)]
    pub library_source: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OneDriveConfig {
    #[serde(default)]
    pub login_url: Option<Url>,
    #[serde(default)]
    pub graph_url: Option<Url>,
}

fn aidaptiv_node() -> String {
    AIDAPTIV_NODE.to_owned()
}

fn namespace() -> String {
    NAMESPACE.to_owned()
}

fn helper_image() -> String {
    HELPER_IMAGE.to_owned()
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
    pub(crate) aidaptiv_claim: Option<String>,
    pub(crate) aidaptiv_node: NodeName,
    pub(crate) namespace: Namespace,
    pub(crate) helper_image: ImageRef,
    pub(crate) student_gib: u32,
    pub(crate) researcher_gib: u32,
    pub(crate) max_file_bytes: u64,
    pub(crate) onedrive: Option<OneDriveEndpoints>,
    pub(crate) library_source: Option<String>,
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
        "datasets.aidaptiv_claim {0:?} is not a claim name: use lowercase letters, digits and '-', such as finetune-datasets, or \"\" to turn the aiDAPTIV copy off"
    )]
    AidaptivClaim(String),
    #[error(
        "datasets.aidaptiv_claim and datasets.claim are both {0:?}: the aiDAPTIV folder must be a different claim"
    )]
    SameClaim(String),
    #[error("datasets.aidaptiv_node {0:?} is not a node name, such as worker-1")]
    Node(String),
    #[error("datasets.namespace {0:?} is not a namespace name, such as reva-finetune")]
    Namespace(String),
    #[error("datasets.helper_image must be a container image without spaces")]
    HelperImage,
    #[error(
        "datasets.student_quota_gib ({student}) must not be more than researcher_quota_gib ({researcher})"
    )]
    Quotas { student: u32, researcher: u32 },
    #[error("datasets.onedrive: {0} is not an address")]
    Endpoint(String),
    #[error(
        "datasets.library_source must be a web address with {{slug}} in it, such as https://files.example.edu/datasets/dataset-{{slug}}-v1.zip"
    )]
    LibrarySource,
}

impl TryFrom<DatasetsConfig> for Settings {
    type Error = SettingsError;

    fn try_from(config: DatasetsConfig) -> Result<Self, Self::Error> {
        if !config.root.is_absolute() {
            return Err(SettingsError::RelativeRoot);
        }
        let claim = chosen(config.claim, CLAIM);
        if let Some(claim) = &claim
            && !is_claim_name(claim)
        {
            return Err(SettingsError::Claim(claim.clone()));
        }
        let aidaptiv_claim = chosen(config.aidaptiv_claim, AIDAPTIV_CLAIM);
        if let Some(aidaptiv) = &aidaptiv_claim {
            if !is_claim_name(aidaptiv) {
                return Err(SettingsError::AidaptivClaim(aidaptiv.clone()));
            }
            if claim.as_ref() == Some(aidaptiv) {
                return Err(SettingsError::SameClaim(aidaptiv.clone()));
            }
        }
        let aidaptiv_node = NodeName::new(config.aidaptiv_node.clone())
            .map_err(|_| SettingsError::Node(config.aidaptiv_node))?;
        let namespace = Namespace::new(config.namespace.clone())
            .map_err(|_| SettingsError::Namespace(config.namespace))?;
        let helper_image =
            ImageRef::new(config.helper_image).map_err(|_| SettingsError::HelperImage)?;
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
        let library_source = config
            .library_source
            .map(|source| source.trim().to_owned())
            .filter(|source| !source.is_empty());
        if library_source.as_deref().is_some_and(|source| {
            !source.contains("{slug}")
                || Url::parse(&source.replace("{slug}", "slug"))
                    .map_or(true, |url| !matches!(url.scheme(), "https" | "http"))
        }) {
            return Err(SettingsError::LibrarySource);
        }
        Ok(Self {
            root: config.root,
            claim,
            aidaptiv_claim,
            aidaptiv_node,
            namespace,
            helper_image,
            student_gib: student,
            researcher_gib: researcher,
            max_file_bytes: u64::from(config.max_file_gib.get()) * GIB,
            onedrive: config
                .onedrive
                .map(OneDriveEndpoints::from_config)
                .transpose()?,
            library_source,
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

    pub fn aidaptiv_claim(&self) -> Option<&str> {
        self.aidaptiv_claim.as_deref()
    }
}

fn chosen(claim: Option<String>, default: &str) -> Option<String> {
    match claim {
        None => Some(default.to_owned()),
        Some(claim) if claim.trim().is_empty() => None,
        Some(claim) => Some(claim),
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

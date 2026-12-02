use std::path::PathBuf;

use serde::Deserialize;
use studio_auth::secret::{SecretFileError, SecretString};
use studio_cluster::kubernetes::{ClusterClient, ServiceRef};
use url::Url;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClusteropsConfig {
    pub api_url: Url,
    pub token_file: PathBuf,
    pub dry_run_only: bool,
    pub pool_label: String,
    pub gpu_resources: Vec<String>,
    pub watched_namespaces: Vec<String>,
    pub alertmanager: ServiceRef,
    pub prometheus: ServiceRef,
    pub grafana_url: Url,
    pub serving: ServingConfig,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServingConfig {
    pub namespace: String,
    pub tiers: Vec<String>,
    pub data_dir: String,
    pub helper_image: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ConsoleError {
    #[error("clusterops.token_file: {0}")]
    Token(#[from] SecretFileError),
    #[error("the cluster console HTTP client could not be built: {0}")]
    Http(#[from] reqwest::Error),
    #[error("clusterops.{0} must list at least one entry")]
    Empty(&'static str),
    #[error("clusterops.pool_label must not be empty")]
    NoPoolLabel,
    #[error("clusterops.serving.namespace must also be listed in clusterops.watched_namespaces")]
    ServingNotWatched,
    #[error("clusterops.serving.data_dir must be an absolute path on the GPU servers")]
    DataDirNotAbsolute,
}

pub struct Console {
    pub(crate) cluster: ClusterClient,
    pub(crate) dry_run_only: bool,
    pub(crate) pool_label: String,
    pub(crate) gpu_resources: Vec<String>,
    pub(crate) watched_namespaces: Vec<String>,
    pub(crate) alertmanager: ServiceRef,
    pub(crate) prometheus: ServiceRef,
    pub(crate) grafana_url: Url,
    pub(crate) serving: ServingConfig,
}

impl Console {
    pub fn connect(config: ClusteropsConfig) -> Result<Self, ConsoleError> {
        let token = SecretString::from_file(&config.token_file)?;
        if config.pool_label.trim().is_empty() {
            return Err(ConsoleError::NoPoolLabel);
        }
        if config.gpu_resources.is_empty() {
            return Err(ConsoleError::Empty("gpu_resources"));
        }
        if config.watched_namespaces.is_empty() {
            return Err(ConsoleError::Empty("watched_namespaces"));
        }
        if config.serving.tiers.is_empty() {
            return Err(ConsoleError::Empty("serving.tiers"));
        }
        if !config
            .watched_namespaces
            .contains(&config.serving.namespace)
        {
            return Err(ConsoleError::ServingNotWatched);
        }
        if !config.serving.data_dir.starts_with('/') {
            return Err(ConsoleError::DataDirNotAbsolute);
        }
        Ok(Self {
            cluster: ClusterClient::new(&config.api_url, token)?,
            dry_run_only: config.dry_run_only,
            pool_label: config.pool_label,
            gpu_resources: config.gpu_resources,
            watched_namespaces: config.watched_namespaces,
            alertmanager: config.alertmanager,
            prometheus: config.prometheus,
            grafana_url: config.grafana_url,
            serving: config.serving,
        })
    }

    pub(crate) fn watches(&self, namespace: &str) -> bool {
        self.watched_namespaces
            .iter()
            .any(|watched| watched == namespace)
    }
}

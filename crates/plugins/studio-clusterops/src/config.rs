use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use studio_auth::secret::{Credential, SecretFileError, SecretSource};
use studio_cluster::kubernetes::{ClusterClient, ServiceRef};
use studio_cluster::rancher::RancherClient;
use url::Url;

use crate::serving;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClusteropsConfig {
    pub api_url: Url,
    pub token_file: Credential,
    pub dry_run_only: bool,
    pub pool_label: String,
    pub gpu_resources: Vec<String>,
    pub watched_namespaces: Vec<String>,
    pub alertmanager: ServiceRef,
    pub prometheus: ServiceRef,
    pub grafana_url: Url,
    #[serde(default)]
    pub offload_dashboard: Option<Url>,
    pub rancher_url: Url,
    #[serde(default = "local_cluster")]
    pub rancher_cluster: String,
    pub session_host: String,
    #[serde(default = "ssh_port")]
    pub session_port: u16,
    pub serving: ServingConfig,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServingConfig {
    pub tiers: Vec<String>,
    pub data_dir: String,
    pub helper_image: String,
    #[serde(default)]
    pub upload_dir: Option<PathBuf>,
    #[serde(default = "gpu_memory_gib")]
    pub gpu_memory_gib: u32,
    #[serde(default = "max_upload_gib")]
    pub max_upload_gib: u32,
}

fn gpu_memory_gib() -> u32 {
    96
}

fn max_upload_gib() -> u32 {
    500
}

fn local_cluster() -> String {
    "local".to_owned()
}

fn ssh_port() -> u16 {
    32222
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
    #[error("clusterops.watched_namespaces must list {0}, where the models are served")]
    ServingNotWatched(&'static str),
    #[error("clusterops.serving.data_dir must be an absolute path on the GPU servers")]
    DataDirNotAbsolute,
    #[error("clusterops.serving.upload_dir must be an absolute path on this server")]
    UploadDirNotAbsolute,
}

const REGISTRY_TIMEOUT: Duration = Duration::from_secs(10);

pub struct Console {
    pub(crate) cluster: ClusterClient,
    pub(crate) dry_run_only: bool,
    pub(crate) pool_label: String,
    pub(crate) gpu_resources: Vec<String>,
    pub(crate) watched_namespaces: Vec<String>,
    pub(crate) alertmanager: ServiceRef,
    pub(crate) prometheus: ServiceRef,
    pub(crate) grafana_url: Url,
    pub(crate) offload_dashboard: Option<Url>,
    pub(crate) rancher: RancherClient,
    pub(crate) rancher_cluster: String,
    pub(crate) session_host: String,
    pub(crate) session_port: u16,
    pub(crate) serving: ServingConfig,
    pub(crate) secrets: Option<Arc<dyn SecretSource>>,
    pub(crate) web: reqwest::Client,
    pub(crate) uploading: tokio::sync::Mutex<()>,
}

impl Console {
    pub fn connect(config: ClusteropsConfig) -> Result<Self, ConsoleError> {
        let token = config.token_file.read()?;
        if config.pool_label.trim().is_empty() {
            return Err(ConsoleError::NoPoolLabel);
        }
        if config.gpu_resources.is_empty() {
            return Err(ConsoleError::Empty("gpu_resources"));
        }
        if config.watched_namespaces.is_empty() {
            return Err(ConsoleError::Empty("watched_namespaces"));
        }
        if config.session_host.trim().is_empty() {
            return Err(ConsoleError::Empty("session_host"));
        }
        if config.serving.tiers.is_empty() {
            return Err(ConsoleError::Empty("serving.tiers"));
        }
        if !config
            .watched_namespaces
            .iter()
            .any(|watched| watched == serving::NAMESPACE)
        {
            return Err(ConsoleError::ServingNotWatched(serving::NAMESPACE));
        }
        if !config.serving.data_dir.starts_with('/') {
            return Err(ConsoleError::DataDirNotAbsolute);
        }
        if config
            .serving
            .upload_dir
            .as_ref()
            .is_some_and(|folder| !folder.is_absolute())
        {
            return Err(ConsoleError::UploadDirNotAbsolute);
        }
        let rancher = RancherClient::new(&config.rancher_url, config.token_file.read()?)?;
        Ok(Self {
            rancher,
            rancher_cluster: config.rancher_cluster,
            session_host: config.session_host,
            session_port: config.session_port,
            cluster: ClusterClient::new(&config.api_url, token)?,
            dry_run_only: config.dry_run_only,
            pool_label: config.pool_label,
            gpu_resources: config.gpu_resources,
            watched_namespaces: config.watched_namespaces,
            alertmanager: config.alertmanager,
            prometheus: config.prometheus,
            grafana_url: config.grafana_url,
            offload_dashboard: config.offload_dashboard,
            serving: config.serving,
            secrets: None,
            uploading: tokio::sync::Mutex::new(()),
            web: reqwest::Client::builder()
                .timeout(REGISTRY_TIMEOUT)
                .build()?,
        })
    }

    #[must_use]
    pub fn with_secrets(mut self, secrets: Arc<dyn SecretSource>) -> Self {
        self.secrets = Some(secrets);
        self
    }

    pub(crate) fn watches(&self, namespace: &str) -> bool {
        self.watched_namespaces
            .iter()
            .any(|watched| watched == namespace)
    }
}

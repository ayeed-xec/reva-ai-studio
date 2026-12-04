use serde::Deserialize;
use studio_auth::secret::{Credential, SecretFileError, SecretString};
use studio_compute::names::{Namespace, ResourceName};
use studio_ports::value::InvalidValue;
use thiserror::Error;
use url::Url;

use super::api::ApiClient;
use super::namespaces::AllowedNamespaces;
use super::provider::KubernetesProvider;

#[derive(Debug, Deserialize)]
pub struct KubernetesSettings {
    pub base_url: Url,
    pub kubernetes_path: String,
    pub token_file: Credential,
    pub namespaces: Vec<String>,
    #[serde(default)]
    pub gpu_namespaces: Vec<String>,
    pub gpu_resources: Vec<String>,
}

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("[compute] in studio.toml has an invalid entry: {0}")]
    Invalid(#[from] InvalidValue),
    #[error(
        "[compute] namespaces is empty; list the namespaces REVA AI Studio may run workloads in"
    )]
    NoNamespaces,
    #[error(
        "[compute] gpu_resources is empty; list the GPU and MIG resource names the cluster advertises"
    )]
    NoGpuResources,
    #[error(
        "[compute] kubernetes_path `{path}` cannot be joined to base_url `{base_url}`: {source}"
    )]
    Path {
        base_url: Url,
        path: String,
        source: url::ParseError,
    },
    #[error("the Rancher service token cannot be read: {0}")]
    Token(#[from] SecretFileError),
    #[error("the HTTP client for the cluster cannot be built: {0}")]
    Client(#[from] reqwest::Error),
}

impl KubernetesSettings {
    pub fn connect(&self) -> Result<KubernetesProvider, SettingsError> {
        self.connect_with(self.token_file.read()?)
    }

    pub fn connect_with(&self, token: SecretString) -> Result<KubernetesProvider, SettingsError> {
        let namespaces = self
            .namespaces
            .iter()
            .map(Namespace::new)
            .collect::<Result<Vec<_>, _>>()?;
        if namespaces.is_empty() {
            return Err(SettingsError::NoNamespaces);
        }
        let gpu_namespaces = self
            .gpu_namespaces
            .iter()
            .map(Namespace::new)
            .collect::<Result<_, _>>()?;
        let gpu_resources = self
            .gpu_resources
            .iter()
            .map(ResourceName::new)
            .collect::<Result<_, _>>()?;
        if self.gpu_resources.is_empty() {
            return Err(SettingsError::NoGpuResources);
        }
        let root = self
            .base_url
            .join(&self.kubernetes_path)
            .map_err(|source| SettingsError::Path {
                base_url: self.base_url.clone(),
                path: self.kubernetes_path.clone(),
                source,
            })?;
        Ok(KubernetesProvider::new(
            ApiClient::new(&root, token)?,
            AllowedNamespaces::new(namespaces),
            gpu_namespaces,
            gpu_resources,
        ))
    }
}

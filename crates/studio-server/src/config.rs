use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use studio_auth::config::IdentityConfig;
use studio_auth::secret::Credential;
use studio_booking::settings::BookingConfig;
use studio_cluster::kubernetes::KubernetesSettings;
use studio_clusterops::config::ClusteropsConfig;
use studio_datasets::DatasetsConfig;
use studio_extensions::ExtensionsConfig;
use studio_finetune::config::FinetuneConfig;
use studio_kaggle::KaggleConfig;
use studio_messaging::config::MessagingConfig;
use studio_models::ModelsConfig;
use studio_queue::config::QueueConfig;
use url::Url;

const DEFAULT_MAX_CONNECTIONS: NonZeroU32 = NonZeroU32::MIN.saturating_add(9);
const DEFAULT_KEY_FILE: &str = "secret_store.key";

#[derive(Debug, Deserialize)]
pub struct Config {
    pub server: ServerConfig,
    pub database: DatabaseConfig,
    #[serde(default)]
    pub secret_store: Option<SecretStoreConfig>,
    #[serde(default)]
    pub emergency_admin: Option<EmergencyAdminConfig>,
    #[serde(default)]
    pub identity: Option<IdentityConfig>,
    #[serde(default)]
    pub inference: Option<InferenceConfig>,
    #[serde(default)]
    pub metrics: Option<MetricsConfig>,
    pub blobs: BlobsConfig,
    #[serde(default)]
    pub monitoring: MonitoringConfig,
    #[serde(default)]
    pub plugins: PluginsConfig,
    #[serde(default)]
    pub notifications: MessagingConfig,
    #[serde(default)]
    pub compute: Option<ComputeConfig>,
    #[serde(default)]
    pub grading: Option<GradingConfig>,
    #[serde(default)]
    pub grants: Option<GrantsConfig>,
    #[serde(default)]
    pub booking: Option<BookingConfig>,
    #[serde(default)]
    pub finetune: Option<FinetuneConfig>,
    #[serde(default)]
    pub queue: Option<QueueConfig>,
    #[serde(default)]
    pub clusterops: Option<ClusteropsConfig>,
    #[serde(default)]
    pub notebooks: Option<NotebooksConfig>,
    #[serde(default)]
    pub datasets: Option<DatasetsConfig>,
    #[serde(default)]
    pub models: Option<ModelsConfig>,
    pub kaggle: Option<KaggleConfig>,
    #[serde(default)]
    pub extensions: Option<ExtensionsConfig>,
    #[serde(default)]
    pub telemetry: TelemetryConfig,
    #[serde(default)]
    pub gpu_import: Option<studio_planner::gpus::cluster::GpuImportConfig>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TelemetryConfig {
    pub langfuse: Option<LangfuseConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LangfuseConfig {
    #[serde(default = "yes")]
    pub enabled: bool,
    pub host: Url,
    pub public_key: String,
    pub secret_key_file: PathBuf,
    #[serde(default = "every_call")]
    pub sample_rate: f64,
    #[serde(default = "yes")]
    pub capture_content: bool,
}

fn yes() -> bool {
    true
}

fn every_call() -> f64 {
    1.0
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretStoreConfig {
    pub key_file: PathBuf,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmergencyAdminConfig {
    pub username: String,
    pub password_file: PathBuf,
    #[serde(default)]
    pub also_admit: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotebooksConfig {
    pub browser_assets: PathBuf,
    pub server_origin: Option<Url>,
    pub hub: Option<NotebookHubConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotebookHubConfig {
    pub url: Url,
    pub token_file: PathBuf,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "adapter", rename_all = "snake_case")]
pub enum ComputeConfig {
    Kubernetes(KubernetesSettings),
    Fake { namespaces: Vec<String> },
}

#[derive(Debug, Deserialize)]
#[serde(tag = "adapter", rename_all = "snake_case", deny_unknown_fields)]
pub enum GradingConfig {
    Docker {
        image: String,
    },
    Service {
        address: String,
        at_once: Option<NonZeroU32>,
    },
    Fake,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "adapter", rename_all = "snake_case", deny_unknown_fields)]
pub enum GrantsConfig {
    Fake {
        student_minutes: u32,
        researcher_minutes: u32,
    },
    Approved,
}

#[derive(Debug, Deserialize)]
pub struct ServerConfig {
    pub listen: SocketAddr,
    pub metrics_listen: SocketAddr,
    pub public_url: Url,
    pub web_dir: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "adapter", rename_all = "snake_case", deny_unknown_fields)]
pub enum InferenceConfig {
    VllmRouter {
        endpoint: Url,
        token_file: Credential,
        default_model: Option<String>,
        #[serde(default)]
        embedding_models: Vec<String>,
        #[serde(default)]
        vision_models: Vec<String>,
        researcher: Option<Box<ResearcherRouterConfig>>,
    },
    Fake,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResearcherRouterConfig {
    pub endpoint: Url,
    pub token_file: Credential,
    #[serde(default)]
    pub embedding_models: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "adapter", rename_all = "snake_case", deny_unknown_fields)]
pub enum MetricsConfig {
    Prometheus {
        endpoint: Url,
        token_file: Credential,
    },
    Fake,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "adapter", rename_all = "snake_case", deny_unknown_fields)]
pub enum BlobsConfig {
    Directory { root: PathBuf },
    Fake,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MonitoringConfig {
    #[serde(default)]
    pub gpus: Vec<GpuConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GpuConfig {
    pub node: String,
    pub index: u32,
    pub mig_instance: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatabaseConfig {
    pub url_file: PathBuf,
    #[serde(default = "default_max_connections")]
    pub max_connections: NonZeroU32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginsConfig {
    #[serde(default)]
    pub enabled: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("could not read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not valid studio.toml: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("{path} is empty; write the Postgres connection URL into it")]
    EmptyDatabaseUrl { path: PathBuf },
    #[error(
        "{path}: [notebooks] server_origin is on the same host as [server] public_url; give notebook servers a host name of their own, or a student's notebook page would run with the Studio session (security finding H1)"
    )]
    NotebooksOnStudioHost { path: PathBuf },
    #[error(
        "{path}: [notebooks] server_origin {origin} is not under the Studio address {studio}; serve notebooks from a name under it, such as notebooks.{studio}, so everything stays on one address"
    )]
    NotebooksOffStudioAddress {
        path: PathBuf,
        origin: String,
        studio: String,
    },
}

fn under_studio(origin: Option<&str>, studio: Option<&str>) -> bool {
    match (origin, studio) {
        (Some(origin), Some(studio)) => origin
            .to_ascii_lowercase()
            .ends_with(&format!(".{}", studio.to_ascii_lowercase())),
        _ => false,
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = read(path)?;
        Self::parse(&text, path)
    }

    pub fn parse(text: &str, path: &Path) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(text).map_err(|source| ConfigError::Parse {
            path: path.to_owned(),
            source,
        })?;
        let studio_host = config.server.public_url.host_str();
        if config
            .notebooks
            .as_ref()
            .and_then(|notebooks| notebooks.server_origin.as_ref())
            .is_some_and(|origin| origin.host_str() == studio_host)
        {
            return Err(ConfigError::NotebooksOnStudioHost {
                path: path.to_owned(),
            });
        }
        if let Some(origin) = config
            .notebooks
            .as_ref()
            .and_then(|notebooks| notebooks.server_origin.as_ref())
            && !under_studio(origin.host_str(), studio_host)
        {
            return Err(ConfigError::NotebooksOffStudioAddress {
                path: path.to_owned(),
                origin: origin.host_str().unwrap_or_default().to_owned(),
                studio: studio_host.unwrap_or_default().to_owned(),
            });
        }
        Ok(config)
    }

    pub fn secret_store_key(&self, config_path: &Path) -> PathBuf {
        self.secret_store.as_ref().map_or_else(
            || {
                config_path
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(DEFAULT_KEY_FILE)
            },
            |store| store.key_file.clone(),
        )
    }
}

impl DatabaseConfig {
    pub fn read_url(&self) -> Result<String, ConfigError> {
        let url = read(&self.url_file)?.trim().to_owned();
        if url.is_empty() {
            return Err(ConfigError::EmptyDatabaseUrl {
                path: self.url_file.clone(),
            });
        }
        Ok(url)
    }
}

fn read(path: &Path) -> Result<String, ConfigError> {
    std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
        path: path.to_owned(),
        source,
    })
}

fn default_max_connections() -> NonZeroU32 {
    DEFAULT_MAX_CONNECTIONS
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use studio_auth::secret::Credential;

    use super::{Config, ConfigError};

    use super::{ComputeConfig, GradingConfig, InferenceConfig, MetricsConfig};

    const MINIMAL: &str = r#"
        [server]
        listen = "127.0.0.1:8080"
        metrics_listen = "127.0.0.1:9464"
        public_url = "https://studio.example.org"

        [database]
        url_file = "/etc/reva-studio/database_url"

        [identity]
        adapter = "local"

        [inference]
        adapter = "fake"

        [metrics]
        adapter = "fake"

        [blobs]
        adapter = "fake"
    "#;

    #[test]
    fn reads_the_minimal_configuration_with_defaults() -> Result<(), ConfigError> {
        let config = Config::parse(MINIMAL, Path::new("studio.toml"))?;

        assert_eq!(config.server.listen.port(), 8080);
        assert_eq!(config.database.max_connections.get(), 10);
        assert_eq!(config.plugins.enabled, Vec::<String>::new());
        assert_eq!(config.server.web_dir, None);
        assert!(matches!(config.inference, Some(InferenceConfig::Fake)));
        assert_eq!(config.monitoring.gpus.len(), 0);
        Ok(())
    }

    #[test]
    fn reads_prometheus_and_the_gpus_to_watch() -> Result<(), ConfigError> {
        let text = MINIMAL.replace(
            "[metrics]\n        adapter = \"fake\"",
            r#"[metrics]
            adapter = "prometheus"
            endpoint = "https://cluster.example.org/prometheus"
            token_file = "/etc/reva-studio/cluster_token"

            [monitoring]
            gpus = [{ node = "gpu-node-a", index = 0 }, { node = "gpu-node-a", index = 1, mig_instance = 2 }]"#,
        );

        let config = Config::parse(&text, Path::new("studio.toml"))?;

        assert!(matches!(
            config.metrics,
            Some(MetricsConfig::Prometheus { .. })
        ));
        assert_eq!(config.monitoring.gpus.len(), 2);
        assert_eq!(config.monitoring.gpus[1].mig_instance, Some(2));
        Ok(())
    }

    #[test]
    fn reads_the_vllm_router_endpoint_and_token_file() -> Result<(), ConfigError> {
        let text = MINIMAL.replace(
            "[inference]\n        adapter = \"fake\"",
            r#"[inference]
            adapter = "vllm_router"
            endpoint = "https://cluster.example.org/student/v1"
            token_file = "/etc/reva-studio/router_token""#,
        );

        let config = Config::parse(&text, Path::new("studio.toml"))?;

        assert!(matches!(
            config.inference,
            Some(InferenceConfig::VllmRouter { ref endpoint, token_file: Credential::File(ref token_file), default_model: None, ref embedding_models, ref vision_models, researcher: None })
                if endpoint.path() == "/student/v1"
                    && embedding_models.is_empty()
                    && vision_models.is_empty()
                    && token_file == Path::new("/etc/reva-studio/router_token")
        ));
        Ok(())
    }

    #[test]
    fn reads_the_researcher_router_beside_the_student_router() -> Result<(), ConfigError> {
        let text = MINIMAL.replace(
            "[inference]\n        adapter = \"fake\"",
            r#"[inference]
            adapter = "vllm_router"
            endpoint = "https://cluster.example.org/student/v1"
            token_file = "/etc/reva-studio/router_token"

            [inference.researcher]
            endpoint = "https://cluster.example.org/researcher/v1"
            token_file = "/etc/reva-studio/researcher_router_token""#,
        );

        let config = Config::parse(&text, Path::new("studio.toml"))?;

        assert!(matches!(
            config.inference,
            Some(InferenceConfig::VllmRouter { researcher: Some(ref researcher), .. })
                if researcher.endpoint.path() == "/researcher/v1"
                    && researcher.embedding_models.is_empty()
                    && matches!(researcher.token_file, Credential::File(ref path) if path == Path::new("/etc/reva-studio/researcher_router_token"))
        ));
        Ok(())
    }

    #[test]
    fn names_a_misspelt_researcher_router_key() {
        let text = MINIMAL.replace(
            "[inference]\n        adapter = \"fake\"",
            r#"[inference]
            adapter = "vllm_router"
            endpoint = "https://cluster.example.org/student/v1"
            token_file = "/etc/reva-studio/router_token"

            [inference.researcher]
            endpoint = "https://cluster.example.org/researcher/v1"
            token_fiel = "/etc/reva-studio/researcher_router_token""#,
        );

        let error = Config::parse(&text, Path::new("studio.toml"))
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();

        assert!(error.contains("token_fiel"), "{error}");
    }

    #[test]
    fn leaves_the_optional_plugin_sections_empty_when_they_are_absent() -> Result<(), ConfigError> {
        let config = Config::parse(MINIMAL, Path::new("studio.toml"))?;

        assert!(config.compute.is_none());
        assert!(config.grading.is_none());
        assert!(config.grants.is_none());
        assert!(config.booking.is_none());
        assert!(config.finetune.is_none());
        assert!(config.clusterops.is_none());
        assert!(config.notebooks.is_none());
        Ok(())
    }

    #[test]
    fn reads_browser_notebooks_with_an_optional_hub() -> Result<(), ConfigError> {
        let text = format!(
            r#"{MINIMAL}
            [notebooks]
            browser_assets = "/opt/reva-studio/jupyterlite"
            server_origin = "https://notebooks.studio.example.org"

            [notebooks.hub]
            url = "http://127.0.0.1:8000/jupyter/"
            token_file = "/etc/reva-studio/jupyterhub_token"
            "#
        );

        let config = Config::parse(&text, Path::new("studio.toml"))?;

        assert!(
            config
                .notebooks
                .is_some_and(|section| section.hub.is_some() && section.server_origin.is_some())
        );
        Ok(())
    }

    #[test]
    fn refuses_notebook_servers_on_another_address() {
        for origin in [
            "https://notebooks.example.org",
            "https://rivo.example.edu",
            "https://studio.example.org.evil.test",
        ] {
            let text = format!(
                r#"{MINIMAL}
                [notebooks]
                browser_assets = "/opt/reva-studio/jupyterlite"
                server_origin = "{origin}"
                "#
            );

            let refused = Config::parse(&text, Path::new("studio.toml"));

            assert!(
                matches!(refused, Err(ConfigError::NotebooksOffStudioAddress { .. })),
                "{origin}: {refused:?}"
            );
        }
    }

    #[test]
    fn refuses_notebook_servers_on_the_studio_host_on_any_port() {
        let text = format!(
            r#"{MINIMAL}
            [notebooks]
            browser_assets = "/opt/reva-studio/jupyterlite"
            server_origin = "https://studio.example.org:8443"
            "#
        );

        let refused = Config::parse(&text, Path::new("studio.toml"));

        assert!(
            matches!(refused, Err(ConfigError::NotebooksOnStudioHost { .. })),
            "{refused:?}"
        );
    }

    #[test]
    fn reads_the_kubernetes_compute_adapter_and_the_docker_grader() -> Result<(), ConfigError> {
        let text = format!(
            r#"{MINIMAL}
            [compute]
            adapter = "kubernetes"
            base_url = "https://cluster.example.org"
            kubernetes_path = "/k8s/clusters/local/"
            token_file = "/etc/reva-studio/cluster_token"
            namespaces = ["reva-finetune"]
            gpu_resources = ["nvidia.com/gpu"]

            [grading]
            adapter = "docker"
            image = "registry.example.org/reva/grader:1"
            "#
        );

        let config = Config::parse(&text, Path::new("studio.toml"))?;

        assert!(matches!(config.compute, Some(ComputeConfig::Kubernetes(_))));
        assert!(matches!(config.grading, Some(GradingConfig::Docker { .. })));
        Ok(())
    }

    #[test]
    fn keeps_sections_that_other_packages_own() -> Result<(), ConfigError> {
        let text = format!("{MINIMAL}\n[cluster]\nbase_url = \"https://gpu.reva.edu.in\"\n");

        let config = Config::parse(&text, Path::new("studio.toml"))?;

        assert_eq!(config.server.metrics_listen.port(), 9464);
        Ok(())
    }

    #[test]
    fn starts_from_the_bootstrap_sections_alone_with_the_key_beside_the_file()
    -> Result<(), ConfigError> {
        let text = r#"
            [server]
            listen = "127.0.0.1:8080"
            metrics_listen = "127.0.0.1:9464"
            public_url = "https://studio.example.org"

            [database]
            url_file = "/etc/reva-studio/database_url"

            [emergency_admin]
            username = "studio.emergency"
            password_file = "/etc/reva-studio/emergency_admin_password"
            also_admit = ["demo.admin"]

            [blobs]
            adapter = "fake"
        "#;

        let config = Config::parse(text, Path::new("/etc/reva-studio/studio.toml"))?;

        assert!(config.identity.is_none());
        assert!(config.inference.is_none());
        assert!(config.metrics.is_none());
        assert_eq!(
            config
                .emergency_admin
                .as_ref()
                .map(|admin| admin.username.as_str()),
            Some("studio.emergency")
        );
        assert_eq!(
            config
                .emergency_admin
                .as_ref()
                .map(|admin| admin.also_admit.as_slice()),
            Some(["demo.admin".to_owned()].as_slice())
        );
        assert_eq!(
            config.secret_store_key(Path::new("/etc/reva-studio/studio.toml")),
            Path::new("/etc/reva-studio/secret_store.key")
        );
        Ok(())
    }

    #[test]
    fn names_the_file_and_the_mistake_when_a_database_key_is_misspelt() {
        let text = MINIMAL.replace("url_file", "url_fiel");

        let error = Config::parse(&text, Path::new("/etc/reva-studio/studio.toml"))
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();

        assert!(error.starts_with("/etc/reva-studio/studio.toml is not valid studio.toml"));
        assert!(error.contains("url_fiel"));
    }
}

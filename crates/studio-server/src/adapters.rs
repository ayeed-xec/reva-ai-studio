use std::sync::Arc;
use std::time::Duration;

use studio_auth::secret::{SecretFileError, SecretString};
use studio_cluster::prometheus::{InvalidEndpoint, PrometheusSource};
use studio_cluster::vllm::{RouterConfig, RouterSetupError, RouterTimeouts, TierRoute, VllmRouter};
use studio_labs::DirectoryBlobStore;
use studio_messaging::config::{MessagingConfig, MessagingConfigError};
use studio_messaging::courier::Courier;
use studio_ports::blobs::BlobStore;
use studio_ports::fakes::{InMemoryBlobStore, RecordedMetrics, ScriptedInference};
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::inference::{InferenceBackend, ModelId, Tier};
use studio_ports::metrics::MetricsSource;
use studio_ports::notifier::{ChannelName, Notifier};
use studio_ports::value::{InvalidValue, SecretText};

use crate::config::{BlobsConfig, GpuConfig, InferenceConfig, MetricsConfig};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const FAKE_CHAT_MODEL: &str = "fake-student-chat";

pub struct Ports {
    pub inference: Arc<dyn InferenceBackend>,
    pub metrics: Arc<dyn MetricsSource>,
    pub blobs: Arc<dyn BlobStore>,
    pub notifier: Arc<dyn Notifier>,
    pub teams_channels: Vec<ChannelName>,
}

#[derive(Debug, thiserror::Error)]
pub enum AdapterError {
    #[error("the cluster HTTP client could not be built: {0}")]
    HttpClient(#[from] reqwest::Error),
    #[error("metrics.token_file: {0}")]
    ClusterToken(#[from] SecretFileError),
    #[error("metrics.endpoint: {0}")]
    PrometheusEndpoint(#[from] InvalidEndpoint),
    #[error("inference.token_file: {0}")]
    RouterToken(SecretFileError),
    #[error("inference.endpoint: {0}")]
    RouterEndpoint(#[from] RouterSetupError),
    #[error("monitoring.gpus: {0}")]
    Gpu(InvalidValue),
    #[error("the fake inference model name is not valid: {0}")]
    FakeModel(InvalidValue),
    #[error(transparent)]
    Notifications(#[from] MessagingConfigError),
}

impl Ports {
    pub fn from_config(
        inference: &InferenceConfig,
        metrics: &MetricsConfig,
        blobs: &BlobsConfig,
        notifications: &MessagingConfig,
    ) -> Result<Self, AdapterError> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()?;
        let courier = Courier::from_config(notifications, http.clone())?;
        Ok(Self {
            inference: inference_backend(inference, http.clone())?,
            metrics: metrics_source(metrics, http)?,
            blobs: blob_store(blobs),
            teams_channels: courier.teams_channels(),
            notifier: Arc::new(courier),
        })
    }
}

fn blob_store(config: &BlobsConfig) -> Arc<dyn BlobStore> {
    match config {
        BlobsConfig::Directory { root } => Arc::new(DirectoryBlobStore::new(root)),
        BlobsConfig::Fake => Arc::new(InMemoryBlobStore::new()),
    }
}

pub fn gpu_devices(gpus: &[GpuConfig]) -> Result<Vec<GpuDevice>, AdapterError> {
    gpus.iter()
        .map(|gpu| {
            let node = NodeName::new(gpu.node.clone()).map_err(AdapterError::Gpu)?;
            Ok(match gpu.mig_instance {
                Some(instance) => GpuDevice::mig(node, gpu.index, instance),
                None => GpuDevice::whole(node, gpu.index),
            })
        })
        .collect()
}

fn inference_backend(
    config: &InferenceConfig,
    http: reqwest::Client,
) -> Result<Arc<dyn InferenceBackend>, AdapterError> {
    match config {
        InferenceConfig::VllmRouter {
            endpoint,
            token_file,
        } => {
            let key = SecretText::new(
                SecretString::from_file(token_file)
                    .map_err(AdapterError::RouterToken)?
                    .expose(),
            );
            let route = TierRoute {
                base_url: endpoint.clone(),
                key,
                embedding_models: Vec::new(),
            };
            let config = RouterConfig {
                student: route.clone(),
                researcher: route,
                timeouts: RouterTimeouts::default(),
            };
            Ok(Arc::new(VllmRouter::new(http, config)?))
        }
        InferenceConfig::Fake => {
            let model = ModelId::new(FAKE_CHAT_MODEL).map_err(AdapterError::FakeModel)?;
            Ok(Arc::new(
                ScriptedInference::new().with_chat_model(Tier::Student, model),
            ))
        }
    }
}

fn metrics_source(
    config: &MetricsConfig,
    http: reqwest::Client,
) -> Result<Arc<dyn MetricsSource>, AdapterError> {
    match config {
        MetricsConfig::Prometheus {
            endpoint,
            token_file,
        } => Ok(Arc::new(PrometheusSource::new(
            http,
            endpoint,
            SecretString::from_file(token_file)?,
        )?)),
        MetricsConfig::Fake => Ok(Arc::new(RecordedMetrics::new())),
    }
}

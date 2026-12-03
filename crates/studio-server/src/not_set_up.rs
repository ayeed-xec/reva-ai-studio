use async_trait::async_trait;
use studio_ports::gpu::GpuDevice;
use studio_ports::inference::{
    ChatRequest, CompletionRequest, Embedding, EmbeddingRequest, InferenceBackend, InferenceError,
    ModelId, ModelInfo, Tier, TokenStream,
};
use studio_ports::metrics::{
    GpuMetric, GpuReading, MetricsError, MetricsSource, Point, RangeQuery, Reading, ServingMetric,
};

const ROUTER: &str =
    "the model router is not set up yet; an administrator sets it in Administration, Connections";
const PROMETHEUS: &str =
    "Prometheus is not set up yet; an administrator sets it in Administration, Connections";

pub(crate) struct RouterNotSetUp;

pub(crate) struct PrometheusNotSetUp;

#[async_trait]
impl InferenceBackend for RouterNotSetUp {
    async fn models(&self, _tier: Tier) -> Result<Vec<ModelInfo>, InferenceError> {
        Ok(Vec::new())
    }

    async fn chat(
        &self,
        _tier: Tier,
        _request: ChatRequest,
    ) -> Result<TokenStream, InferenceError> {
        Err(InferenceError::Unavailable(ROUTER.to_owned()))
    }

    async fn complete(
        &self,
        _tier: Tier,
        _request: CompletionRequest,
    ) -> Result<TokenStream, InferenceError> {
        Err(InferenceError::Unavailable(ROUTER.to_owned()))
    }

    async fn embed(
        &self,
        _tier: Tier,
        _request: EmbeddingRequest,
    ) -> Result<Vec<Embedding>, InferenceError> {
        Err(InferenceError::Unavailable(ROUTER.to_owned()))
    }
}

#[async_trait]
impl MetricsSource for PrometheusNotSetUp {
    async fn gpu_now(
        &self,
        _metric: GpuMetric,
        _devices: &[GpuDevice],
    ) -> Result<Vec<GpuReading>, MetricsError> {
        Err(MetricsError::Unavailable(PROMETHEUS.to_owned()))
    }

    async fn gpu_range(
        &self,
        _metric: GpuMetric,
        _device: &GpuDevice,
        _query: &RangeQuery,
    ) -> Result<Vec<Point>, MetricsError> {
        Err(MetricsError::Unavailable(PROMETHEUS.to_owned()))
    }

    async fn serving_now(
        &self,
        _metric: ServingMetric,
        _model: &ModelId,
    ) -> Result<Reading, MetricsError> {
        Err(MetricsError::Unavailable(PROMETHEUS.to_owned()))
    }
}

use async_trait::async_trait;
use studio_auth::sealed::SecretStoreError;
use studio_auth::secret::{SecretSource, SecretStamp, SecretString};
use studio_auth::user::UserId;
use studio_ports::datasets::{
    DatasetError, DatasetFile, DatasetImports, DatasetLibrary, DatasetSlug, DeclaredDataset,
    ImportFailed, Imported, MountedDataset, SmallDataset, SmallText,
};
use studio_ports::gpu::GpuDevice;
use studio_ports::inference::{
    ChatRequest, CompletionRequest, EmbeddingRequest, Embeddings, InferenceBackend, InferenceError,
    ModelId, ModelInfo, Tier, TokenStream, ToolChatError, ToolChatRequest, ToolTokenStream,
};
use studio_ports::metrics::{
    ClusterMetric, ClusterSnapshot, GpuMetric, GpuReading, MetricsError, MetricsSource,
    PodGpuMemory, Point, RangeQuery, Reading, ServingMetric,
};
use studio_ports::roster::PersonId;
use time::OffsetDateTime;
use uuid::Uuid;

const ROUTER: &str =
    "the model router is not set up yet; an administrator sets it in Administration, Connections";
const PROMETHEUS: &str =
    "Prometheus is not set up yet; an administrator sets it in Administration, Connections";

pub(crate) struct RouterNotSetUp;

pub(crate) struct PrometheusNotSetUp;

pub(crate) struct LibraryNotSetUp;

#[async_trait]
impl DatasetLibrary for LibraryNotSetUp {
    async fn notebook_datasets(
        &self,
        _person: PersonId,
    ) -> Result<Vec<MountedDataset>, DatasetError> {
        Ok(Vec::new())
    }

    async fn attachable(
        &self,
        _person: PersonId,
        slugs: &[DatasetSlug],
    ) -> Result<Vec<MountedDataset>, DatasetError> {
        match slugs.first() {
            Some(slug) => Err(DatasetError::NotVisible(slug.clone())),
            None => Ok(Vec::new()),
        }
    }

    async fn visible(
        &self,
        _person: PersonId,
        _slugs: &[DatasetSlug],
    ) -> Result<Vec<MountedDataset>, DatasetError> {
        Ok(Vec::new())
    }

    async fn files(&self, _dataset: &MountedDataset) -> Result<Vec<DatasetFile>, DatasetError> {
        Ok(Vec::new())
    }

    async fn read(
        &self,
        _dataset: &MountedDataset,
        _path: &str,
        _max_bytes: u64,
    ) -> Result<Option<Vec<u8>>, DatasetError> {
        Ok(None)
    }

    async fn small_text_datasets(
        &self,
        _person: PersonId,
        _max_bytes: u64,
    ) -> Result<Vec<SmallDataset>, DatasetError> {
        Ok(Vec::new())
    }

    async fn small_text(
        &self,
        _person: PersonId,
        _dataset: Uuid,
        _max_bytes: u64,
    ) -> Result<Option<SmallText>, DatasetError> {
        Ok(None)
    }

    fn claim(&self) -> Option<String> {
        None
    }
}

#[async_trait]
impl DatasetImports for LibraryNotSetUp {
    async fn import(
        &self,
        _by: PersonId,
        _dataset: &DeclaredDataset,
    ) -> Result<Imported, ImportFailed> {
        Err(ImportFailed(
            "the Datasets plugin is not turned on in this studio; ask IT to add it to studio.toml"
                .to_owned(),
        ))
    }
}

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

    async fn chat_with_tools(
        &self,
        _tier: Tier,
        _request: ToolChatRequest,
    ) -> Result<ToolTokenStream, ToolChatError> {
        Err(InferenceError::Unavailable(ROUTER.to_owned()).into())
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
    ) -> Result<Embeddings, InferenceError> {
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

    async fn cluster_now(&self) -> Result<ClusterSnapshot, MetricsError> {
        Err(MetricsError::Unavailable(PROMETHEUS.to_owned()))
    }

    async fn cluster_range(
        &self,
        _metric: ClusterMetric,
        _query: &RangeQuery,
    ) -> Result<Vec<Point>, MetricsError> {
        Err(MetricsError::Unavailable(PROMETHEUS.to_owned()))
    }
    async fn gpu_memory_by_pod(
        &self,
        _window: std::time::Duration,
    ) -> Result<Vec<PodGpuMemory>, MetricsError> {
        Err(MetricsError::Unavailable(PROMETHEUS.to_owned()))
    }
}

pub(crate) struct SecretsNotSetUp;

#[async_trait]
impl SecretSource for SecretsNotSetUp {
    async fn read(&self, _name: &str) -> Result<Option<SecretString>, SecretStoreError> {
        Ok(None)
    }

    async fn stamp(&self, _name: &str) -> Result<Option<SecretStamp>, SecretStoreError> {
        Ok(None)
    }

    async fn write(
        &self,
        _name: &str,
        _value: &SecretString,
        _by: UserId,
        _now: OffsetDateTime,
    ) -> Result<(), SecretStoreError> {
        Err(SecretStoreError::Seal)
    }

    async fn delete(&self, _name: &str) -> Result<(), SecretStoreError> {
        Ok(())
    }
}

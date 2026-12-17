use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use studio_ports::blobs::{BlobError, BlobKey, BlobStore};
use studio_ports::contract;
use studio_ports::contract::inference::InferenceFixture;
use studio_ports::contract::metrics::MetricsFixture;
use studio_ports::fakes::{InMemoryBlobStore, RecordedMetrics, ScriptedInference};
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::inference::{
    ChatRequest, CompletionRequest, EmbeddingRequest, Embeddings, InferenceBackend, InferenceError,
    ModelId, ModelInfo, StreamEvent, Tier, TokenStream, ToolChatError, ToolChatRequest,
    ToolTokenStream,
};
use studio_ports::metrics::{
    ClusterMetric, ClusterSnapshot, GpuMetric, GpuReading, MetricsError, MetricsSource,
    PodGpuMemory, Point, RangeQuery, Reading, ServingMetric,
};
use time::OffsetDateTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct OverwritingStore(InMemoryBlobStore);

#[async_trait]
impl BlobStore for OverwritingStore {
    async fn put(&self, key: &BlobKey, bytes: Vec<u8>) -> Result<(), BlobError> {
        self.0.delete(key).await?;
        self.0.put(key, bytes).await
    }

    async fn get(&self, key: &BlobKey) -> Result<Vec<u8>, BlobError> {
        self.0.get(key).await
    }

    async fn delete(&self, key: &BlobKey) -> Result<(), BlobError> {
        self.0.delete(key).await
    }

    async fn list(&self, prefix: &BlobKey) -> Result<Vec<BlobKey>, BlobError> {
        self.0.list(prefix).await
    }
}

#[tokio::test]
async fn store_that_overwrites_files_breaks_the_contract() -> TestResult {
    let store = OverwritingStore(InMemoryBlobStore::new());
    let outcome = contract::blobs::run(&store, &BlobKey::new("contract")?).await;
    assert_eq!(
        outcome.map_err(|violation| violation.check()),
        Err("stored_file_is_never_overwritten")
    );
    Ok(())
}

struct ZeroForMissing(RecordedMetrics);

#[async_trait]
impl MetricsSource for ZeroForMissing {
    async fn gpu_now(
        &self,
        metric: GpuMetric,
        devices: &[GpuDevice],
    ) -> Result<Vec<GpuReading>, MetricsError> {
        let readings = self.0.gpu_now(metric, devices).await?;
        Ok(readings
            .into_iter()
            .map(|reading| GpuReading {
                reading: match reading.reading {
                    Reading::NoData => Reading::Value(0.0),
                    measured @ Reading::Value(_) => measured,
                },
                ..reading
            })
            .collect())
    }

    async fn gpu_range(
        &self,
        metric: GpuMetric,
        device: &GpuDevice,
        query: &RangeQuery,
    ) -> Result<Vec<Point>, MetricsError> {
        self.0.gpu_range(metric, device, query).await
    }

    async fn serving_now(
        &self,
        metric: ServingMetric,
        model: &ModelId,
    ) -> Result<Reading, MetricsError> {
        self.0.serving_now(metric, model).await
    }

    async fn cluster_now(&self) -> Result<ClusterSnapshot, MetricsError> {
        self.0.cluster_now().await
    }

    async fn cluster_range(
        &self,
        metric: ClusterMetric,
        query: &RangeQuery,
    ) -> Result<Vec<Point>, MetricsError> {
        self.0.cluster_range(metric, query).await
    }

    async fn gpu_memory_by_pod(&self, window: Duration) -> Result<Vec<PodGpuMemory>, MetricsError> {
        self.0.gpu_memory_by_pod(window).await
    }
}

#[tokio::test]
async fn source_that_reports_zero_for_missing_series_breaks_the_contract() -> TestResult {
    let node = NodeName::new("worker-2")?;
    let start = OffsetDateTime::UNIX_EPOCH;
    let minute = Duration::from_secs(60);
    let fixture = MetricsFixture {
        metric: GpuMetric::Utilisation,
        present: GpuDevice::whole(node.clone(), 0),
        absent: GpuDevice::whole(node, 1),
        window: RangeQuery::new(start, start + minute * 10, minute)?,
        model: ModelId::new("student-chat")?,
    };
    let recorded = RecordedMetrics::new();
    recorded.record_gpu(
        &fixture.present,
        fixture.metric,
        [Point {
            at: start,
            value: 92.0,
        }],
    );
    let outcome = contract::metrics::run(&ZeroForMissing(recorded), &fixture).await;
    assert_eq!(
        outcome.map_err(|violation| violation.check()),
        Err("readings_follow_requested_devices")
    );
    Ok(())
}

struct StreamWithoutFinish(ScriptedInference);

impl StreamWithoutFinish {
    fn tokens_only(stream: TokenStream) -> TokenStream {
        stream
            .filter(|event| std::future::ready(!matches!(event, Ok(StreamEvent::Finished(_)))))
            .boxed()
    }
}

#[async_trait]
impl InferenceBackend for StreamWithoutFinish {
    async fn models(&self, tier: Tier) -> Result<Vec<ModelInfo>, InferenceError> {
        self.0.models(tier).await
    }

    async fn chat(&self, tier: Tier, request: ChatRequest) -> Result<TokenStream, InferenceError> {
        self.0.chat(tier, request).await.map(Self::tokens_only)
    }

    async fn chat_with_tools(
        &self,
        tier: Tier,
        request: ToolChatRequest,
    ) -> Result<ToolTokenStream, ToolChatError> {
        self.0.chat_with_tools(tier, request).await
    }

    async fn complete(
        &self,
        tier: Tier,
        request: CompletionRequest,
    ) -> Result<TokenStream, InferenceError> {
        self.0.complete(tier, request).await.map(Self::tokens_only)
    }

    async fn embed(
        &self,
        tier: Tier,
        request: EmbeddingRequest,
    ) -> Result<Embeddings, InferenceError> {
        self.0.embed(tier, request).await
    }
}

#[tokio::test]
async fn stream_that_never_finishes_breaks_the_contract() -> TestResult {
    let fixture = InferenceFixture {
        tier: Tier::Student,
        chat_model: ModelId::new("student-chat")?,
        embedding_model: ModelId::new("student-embed")?,
        missing_model: ModelId::new("not-served")?,
    };
    let backend = StreamWithoutFinish(
        ScriptedInference::new()
            .with_chat_model(fixture.tier, fixture.chat_model.clone())
            .with_embedding_model(fixture.tier, fixture.embedding_model.clone()),
    );
    let outcome = contract::inference::run(&backend, &fixture).await;
    assert_eq!(
        outcome.map_err(|violation| violation.check()),
        Err("chat_streams_tokens_then_one_finish")
    );
    Ok(())
}

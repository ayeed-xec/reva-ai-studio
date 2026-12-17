use std::sync::{Arc, OnceLock, PoisonError, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use studio_booking::aidaptiv::{AccountError, ClusterAccounts, Standing};
use studio_clusterops::config::Console;
use studio_clusterops::firing_alerts;
use studio_compute::finetune::{FinetuneSettings, FinetuneSpace, HomeClaim, SessionPod};
use studio_compute::labels::Labels;
use studio_compute::names::{Namespace, WorkloadName};
use studio_compute::node::GpuReading as NodeReading;
use studio_compute::provider::{ComputeError, ComputeProvider};
use studio_compute::workload::{Workload, WorkloadPhase, WorkloadSpec};
use studio_monitoring::{ClusterAlert, ClusterAlerts};
use studio_plugin::UserId;
use studio_ports::gpu::GpuDevice;
use studio_ports::inference::{
    ChatRequest, CompletionRequest, EmbeddingRequest, Embeddings, InferenceBackend, InferenceError,
    ModelId, ModelInfo, Tier, TokenStream, ToolChatError, ToolChatRequest, ToolTokenStream,
};
use studio_ports::metrics::{
    ClusterMetric, ClusterSnapshot, GpuMetric, GpuReading, MetricsError, MetricsSource,
    PodGpuMemory, Point, RangeQuery, Reading, ServingMetric,
};

pub struct Live<T: ?Sized>(Arc<RwLock<Arc<T>>>);

impl<T: ?Sized> Clone for Live<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T: ?Sized> Live<T> {
    pub fn new(value: Arc<T>) -> Self {
        Self(Arc::new(RwLock::new(value)))
    }

    pub fn current(&self) -> Arc<T> {
        Arc::clone(&self.0.read().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn swap(&self, value: Arc<T>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = value;
    }

    pub fn shared(&self) -> Arc<RwLock<Arc<T>>> {
        Arc::clone(&self.0)
    }
}

#[derive(Clone)]
pub struct Clients {
    pub inference: Live<dyn InferenceBackend>,
    pub metrics: Live<dyn MetricsSource>,
    pub compute: Option<Live<dyn ComputeProvider>>,
    pub cluster: ClusterClients,
}

impl Clients {
    pub fn of(inference: Arc<dyn InferenceBackend>, metrics: Arc<dyn MetricsSource>) -> Self {
        Self {
            inference: Live::new(inference),
            metrics: Live::new(metrics),
            compute: None,
            cluster: ClusterClients::default(),
        }
    }
}

#[derive(Clone, Default)]
pub struct ClusterClients {
    pub console: Arc<OnceLock<Live<Console>>>,
    pub space: Arc<OnceLock<Live<dyn FinetuneSpace>>>,
    pub accounts: Arc<OnceLock<Live<dyn ClusterAccounts>>>,
}

#[async_trait]
impl InferenceBackend for Live<dyn InferenceBackend> {
    async fn models(&self, tier: Tier) -> Result<Vec<ModelInfo>, InferenceError> {
        self.current().models(tier).await
    }

    async fn chat(&self, tier: Tier, request: ChatRequest) -> Result<TokenStream, InferenceError> {
        self.current().chat(tier, request).await
    }

    async fn chat_with_tools(
        &self,
        tier: Tier,
        request: ToolChatRequest,
    ) -> Result<ToolTokenStream, ToolChatError> {
        self.current().chat_with_tools(tier, request).await
    }

    async fn complete(
        &self,
        tier: Tier,
        request: CompletionRequest,
    ) -> Result<TokenStream, InferenceError> {
        self.current().complete(tier, request).await
    }

    async fn embed(
        &self,
        tier: Tier,
        request: EmbeddingRequest,
    ) -> Result<Embeddings, InferenceError> {
        self.current().embed(tier, request).await
    }
}

#[async_trait]
impl MetricsSource for Live<dyn MetricsSource> {
    async fn gpu_now(
        &self,
        metric: GpuMetric,
        devices: &[GpuDevice],
    ) -> Result<Vec<GpuReading>, MetricsError> {
        self.current().gpu_now(metric, devices).await
    }

    async fn gpu_range(
        &self,
        metric: GpuMetric,
        device: &GpuDevice,
        query: &RangeQuery,
    ) -> Result<Vec<Point>, MetricsError> {
        self.current().gpu_range(metric, device, query).await
    }

    async fn serving_now(
        &self,
        metric: ServingMetric,
        model: &ModelId,
    ) -> Result<Reading, MetricsError> {
        self.current().serving_now(metric, model).await
    }

    async fn cluster_now(&self) -> Result<ClusterSnapshot, MetricsError> {
        self.current().cluster_now().await
    }

    async fn cluster_range(
        &self,
        metric: ClusterMetric,
        query: &RangeQuery,
    ) -> Result<Vec<Point>, MetricsError> {
        self.current().cluster_range(metric, query).await
    }

    async fn gpu_memory_by_pod(&self, window: Duration) -> Result<Vec<PodGpuMemory>, MetricsError> {
        self.current().gpu_memory_by_pod(window).await
    }
}

#[async_trait]
impl ComputeProvider for Live<dyn ComputeProvider> {
    async fn gpu_nodes(&self, namespaces: &[Namespace]) -> Result<NodeReading, ComputeError> {
        self.current().gpu_nodes(namespaces).await
    }

    async fn create_workload(&self, spec: &WorkloadSpec) -> Result<Workload, ComputeError> {
        self.current().create_workload(spec).await
    }

    async fn workload(
        &self,
        namespace: &Namespace,
        name: &WorkloadName,
    ) -> Result<Option<Workload>, ComputeError> {
        self.current().workload(namespace, name).await
    }

    async fn delete_workload(
        &self,
        namespace: &Namespace,
        name: &WorkloadName,
        grace: Duration,
    ) -> Result<(), ComputeError> {
        self.current().delete_workload(namespace, name, grace).await
    }

    async fn list_workloads(
        &self,
        namespace: &Namespace,
        matching: &Labels,
    ) -> Result<Vec<Workload>, ComputeError> {
        self.current().list_workloads(namespace, matching).await
    }
}

#[async_trait]
impl FinetuneSpace for Live<dyn FinetuneSpace> {
    async fn settings(&self) -> Result<FinetuneSettings, ComputeError> {
        self.current().settings().await
    }

    async fn session_pods(&self) -> Result<Vec<SessionPod>, ComputeError> {
        self.current().session_pods().await
    }

    async fn has_claim(&self, name: &str) -> Result<bool, ComputeError> {
        self.current().has_claim(name).await
    }

    async fn create_home(&self, home: &HomeClaim) -> Result<(), ComputeError> {
        self.current().create_home(home).await
    }

    async fn start_pod(&self, name: &str, manifest: &str) -> Result<(), ComputeError> {
        self.current().start_pod(name, manifest).await
    }

    async fn stop_pod(&self, name: &str, grace: Duration) -> Result<(), ComputeError> {
        self.current().stop_pod(name, grace).await
    }

    async fn start_job(&self, name: &str, manifest: &str) -> Result<(), ComputeError> {
        self.current().start_job(name, manifest).await
    }

    async fn job(&self, name: &str) -> Result<Option<WorkloadPhase>, ComputeError> {
        self.current().job(name).await
    }

    async fn stop_job(&self, name: &str, grace: Duration) -> Result<(), ComputeError> {
        self.current().stop_job(name, grace).await
    }

    async fn job_log(&self, name: &str, tail_lines: u32) -> Result<Option<String>, ComputeError> {
        self.current().job_log(name, tail_lines).await
    }
}

#[async_trait]
impl ClusterAccounts for Live<dyn ClusterAccounts> {
    async fn standing(&self, holder: UserId) -> Result<Standing, AccountError> {
        self.current().standing(holder).await
    }
}

pub struct ConsoleAlerts(pub Arc<OnceLock<Live<Console>>>);

#[async_trait]
impl ClusterAlerts for ConsoleAlerts {
    async fn firing(&self) -> Result<Vec<ClusterAlert>, String> {
        let Some(console) = self.0.get().map(Live::current) else {
            return Ok(Vec::new());
        };
        let firing = firing_alerts(&console)
            .await
            .map_err(|error| error.to_string())?;
        Ok(firing
            .into_iter()
            .map(|alert| ClusterAlert {
                name: alert.name,
                severity: alert.severity,
                summary: alert.summary,
                since: alert.since,
            })
            .collect())
    }
}

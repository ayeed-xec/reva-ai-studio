use async_trait::async_trait;
use studio_ports::gpu::NodeName;

use crate::provider::ComputeError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutRun {
    Running,
    Succeeded,
    Failed,
}

#[async_trait]
pub trait CardOps: Send + Sync {
    async fn scale_engine(&self, engine: &str, replicas: u32) -> Result<(), ComputeError>;

    async fn engine_pods(&self, engine: &str) -> Result<u32, ComputeError>;

    async fn write_layout(&self, node: &NodeName, layout: &str) -> Result<(), ComputeError>;

    async fn layout_run(&self, node: &NodeName) -> Result<Option<LayoutRun>, ComputeError>;

    async fn restart_exporter(&self, node: &NodeName) -> Result<(), ComputeError>;
}

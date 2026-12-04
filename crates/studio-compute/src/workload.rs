use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::time::Duration;

use studio_ports::gpu::NodeName;

use crate::labels::Labels;
use crate::names::{ClaimName, ImageRef, Namespace, ResourceName, WorkloadName};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkloadKind {
    Session,
    BatchJob,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuRequest {
    pub resource: ResourceName,
    pub count: NonZeroU32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimMount {
    pub claim: ClaimName,
    pub mount_path: String,
    pub sub_path: Option<String>,
    pub read_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkloadSpec {
    pub namespace: Namespace,
    pub name: WorkloadName,
    pub kind: WorkloadKind,
    pub image: ImageRef,
    pub command: Vec<String>,
    pub labels: Labels,
    pub gpu: Option<GpuRequest>,
    pub pinned_node: Option<NodeName>,
    pub memory_mib: NonZeroU32,
    pub env: BTreeMap<String, String>,
    pub volumes: Vec<ClaimMount>,
    pub deadline: Option<Duration>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkloadPhase {
    Pending,
    Running,
    Succeeded,
    Failed(String),
    Terminating,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workload {
    pub spec: WorkloadSpec,
    pub phase: WorkloadPhase,
    pub scheduled_on: Option<NodeName>,
    pub report: Option<String>,
    pub address: Option<String>,
}

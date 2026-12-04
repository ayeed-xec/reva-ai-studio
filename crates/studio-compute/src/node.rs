use studio_ports::gpu::NodeName;

use crate::names::{Namespace, ResourceName};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuNode {
    pub name: NodeName,
    pub schedulable: bool,
    pub gpus: Vec<GpuResource>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuResource {
    pub resource: ResourceName,
    pub capacity: u32,
    pub allocatable: u32,
    pub in_use: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GpuReading {
    pub nodes: Vec<GpuNode>,
    pub unread: Vec<UnreadNamespace>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadNamespace {
    pub namespace: Namespace,
    pub reason: String,
}

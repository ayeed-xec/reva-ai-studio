use studio_ports::gpu::NodeName;

use crate::names::ResourceName;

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

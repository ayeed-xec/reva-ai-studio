use studio_compute::contract::{self, ComputeFixture};
use studio_compute::fakes::InMemoryCompute;
use studio_compute::names::{ImageRef, Namespace, ResourceName};
use studio_compute::node::{GpuNode, GpuResource};
use studio_ports::contract::{Checked, ContractViolation};
use studio_ports::gpu::NodeName;

#[tokio::test]
async fn in_memory_compute_meets_contract() -> Result<(), ContractViolation> {
    let fixture = ComputeFixture {
        allowed: Namespace::new("reva-finetune").during("fixture")?,
        forbidden: Namespace::new("kube-system").during("fixture")?,
        image: ImageRef::new("registry.example.org/reva/session:1.0").during("fixture")?,
    };
    let researcher_node = GpuNode {
        name: NodeName::new("worker-1").during("fixture")?,
        schedulable: true,
        gpus: vec![GpuResource {
            resource: ResourceName::new("nvidia.com/mig-4g.48gb").during("fixture")?,
            capacity: 4,
            allocatable: 4,
            in_use: 1,
        }],
    };
    let compute = InMemoryCompute::new([fixture.allowed.clone()]).with_node(researcher_node);
    contract::run(&compute, &fixture).await
}

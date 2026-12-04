use studio_compute::names::ResourceName;
use studio_compute::node::{GpuNode, GpuResource};
use studio_compute::provider::ComputeProvider;
use studio_ports::gpu::NodeName;

use crate::support::fake_api::FakeKubernetes;
use crate::support::{MIG, TestResult, provider};

fn node(name: &str, schedulable: bool, gpu: GpuResource) -> TestResult<GpuNode> {
    Ok(GpuNode {
        name: NodeName::new(name)?,
        schedulable,
        gpus: vec![gpu],
    })
}

fn resource(name: &str, capacity: u32, allocatable: u32, in_use: u32) -> TestResult<GpuResource> {
    Ok(GpuResource {
        resource: ResourceName::new(name)?,
        capacity,
        allocatable,
        in_use,
    })
}

#[tokio::test]
async fn lists_whole_gpus_and_mig_slices_with_what_running_pods_hold() -> TestResult {
    let fake = FakeKubernetes::start().await?;

    let reading = provider(&fake)?.gpu_nodes(&[]).await?;

    assert_eq!(reading.unread.len(), 0);
    assert_eq!(
        reading.nodes,
        vec![
            node("gpu-student-01", true, resource("nvidia.com/gpu", 2, 2, 1)?)?,
            node(
                "gpu-student-02",
                false,
                resource("nvidia.com/gpu", 2, 1, 0)?
            )?,
            node("gpu-researcher-01", true, resource(MIG, 4, 4, 3)?)?,
        ]
    );
    Ok(())
}

#[tokio::test]
async fn nodes_without_a_configured_gpu_resource_are_left_out() -> TestResult {
    let fake = FakeKubernetes::start().await?;

    let nodes = provider(&fake)?.gpu_nodes(&[]).await?.nodes;

    assert!(nodes.iter().all(|node| node.name.as_str() != "control-01"));
    Ok(())
}

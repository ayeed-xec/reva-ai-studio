use std::collections::BTreeMap;
use std::time::Duration;

use studio_compute::fakes::{Deletion, InMemoryCompute};
use studio_compute::labels::Labels;
use studio_compute::names::{
    ImageRef, LabelKey, LabelValue, Namespace, ResourceName, WorkloadName,
};
use studio_compute::provider::{ComputeError, ComputeProvider};
use studio_compute::workload::{GpuRequest, WorkloadKind, WorkloadPhase, WorkloadSpec};
use studio_ports::gpu::NodeName;
use tokio::time::Instant;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn booking_session(booking: &str) -> Result<WorkloadSpec, Box<dyn std::error::Error>> {
    Ok(WorkloadSpec {
        namespace: Namespace::new("reva-finetune")?,
        name: WorkloadName::new(format!("booking-{booking}"))?,
        kind: WorkloadKind::Session,
        image: ImageRef::new("registry.example.org/reva/session:1.0")?,
        command: Vec::new(),
        labels: Labels::new().with(
            LabelKey::new("studio.reva.edu.in/booking")?,
            LabelValue::new(booking)?,
        ),
        gpu: Some(GpuRequest {
            resource: ResourceName::new("nvidia.com/mig-2g.24gb")?,
            count: 1.try_into()?,
        }),
        pinned_node: Some(NodeName::new("worker-2")?),
        memory_mib: 8192.try_into()?,
        env: BTreeMap::new(),
        volumes: Vec::new(),
        deadline: None,
    })
}

fn compute() -> Result<InMemoryCompute, Box<dyn std::error::Error>> {
    Ok(InMemoryCompute::new([Namespace::new("reva-finetune")?]))
}

#[tokio::test]
async fn new_workload_is_pending_on_its_pinned_node() -> TestResult {
    let compute = compute()?;
    let spec = booking_session("b-1042")?;
    let workload = compute.create_workload(&spec).await?;
    assert_eq!(workload.phase, WorkloadPhase::Pending);
    assert_eq!(workload.scheduled_on, spec.pinned_node);
    Ok(())
}

#[tokio::test]
async fn phase_set_by_the_test_is_read_back() -> TestResult {
    let compute = compute()?;
    let spec = booking_session("b-1042")?;
    compute.create_workload(&spec).await?;
    assert!(compute.set_phase(&spec.namespace, &spec.name, WorkloadPhase::Running));
    let read = compute.workload(&spec.namespace, &spec.name).await?;
    assert_eq!(
        read.map(|workload| workload.phase),
        Some(WorkloadPhase::Running)
    );
    assert!(!compute.set_phase(
        &spec.namespace,
        &WorkloadName::new("absent")?,
        WorkloadPhase::Running
    ));
    Ok(())
}

#[tokio::test]
async fn deletion_records_the_grace_period_given() -> TestResult {
    let compute = compute()?;
    let spec = booking_session("b-1042")?;
    compute.create_workload(&spec).await?;
    let grace = Duration::from_secs(300);
    compute
        .delete_workload(&spec.namespace, &spec.name, grace)
        .await?;
    compute
        .delete_workload(&spec.namespace, &spec.name, grace)
        .await?;
    assert_eq!(
        compute.deletions(),
        vec![Deletion {
            namespace: spec.namespace,
            name: spec.name,
            grace
        }]
    );
    Ok(())
}

#[tokio::test]
async fn listing_by_booking_label_finds_only_that_booking() -> TestResult {
    let compute = compute()?;
    let first = booking_session("b-1042")?;
    let second = booking_session("b-1043")?;
    compute.create_workload(&first).await?;
    compute.create_workload(&second).await?;
    let listed = compute
        .list_workloads(&first.namespace, &first.labels)
        .await?;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed.first().map(|workload| &workload.spec), Some(&first));
    let all = compute
        .list_workloads(&first.namespace, &Labels::new())
        .await?;
    assert_eq!(all.len(), 2);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn injected_failure_and_latency_reach_the_caller() -> TestResult {
    let compute = compute()?;
    let spec = booking_session("b-1042")?;
    let down = ComputeError::Unavailable("Rancher proxy timed out".to_owned());
    compute.faults().delay_each_call(Duration::from_secs(3));
    compute.faults().fail_next_call(down.clone());
    let started = Instant::now();
    assert_eq!(compute.create_workload(&spec).await, Err(down));
    assert_eq!(started.elapsed(), Duration::from_secs(3));
    assert_eq!(
        compute.workload(&spec.namespace, &spec.name).await,
        Ok(None)
    );
    Ok(())
}

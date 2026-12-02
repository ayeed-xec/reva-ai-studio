use std::time::Duration;

use studio_compute::labels::Labels;
use studio_compute::names::Namespace;
use studio_compute::provider::{ComputeError, ComputeProvider};
use studio_compute::workload::{WorkloadKind, WorkloadSpec};

use crate::support::fake_api::FakeKubernetes;
use crate::support::{TestResult, booked, provider};

#[tokio::test]
async fn namespaces_outside_the_configured_list_never_reach_the_cluster() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let provider = provider(&fake)?;
    let foreign = Namespace::new("kube-system")?;
    let spec = WorkloadSpec {
        namespace: foreign.clone(),
        ..booked("session-b-2350", WorkloadKind::Session, "b-2350")?
    };

    let outcomes = [
        provider.create_workload(&spec).await.map(drop),
        provider.workload(&foreign, &spec.name).await.map(drop),
        provider
            .list_workloads(&foreign, &Labels::new())
            .await
            .map(drop),
        provider
            .delete_workload(&foreign, &spec.name, Duration::ZERO)
            .await,
    ];

    let refused = Err(ComputeError::NamespaceNotAllowed(foreign));
    assert!(outcomes.iter().all(|outcome| *outcome == refused));
    assert_eq!(fake.calls(), 0);
    Ok(())
}

use std::env;
use std::path::PathBuf;

use studio_auth::secret::SecretString;
use studio_cluster::kubernetes::{KubernetesProvider, KubernetesSettings};
use studio_compute::labels::Labels;
use studio_compute::names::{Namespace, WorkloadName};
use studio_compute::provider::ComputeProvider;
use url::Url;

use crate::support::TestResult;

fn variable(name: &str) -> TestResult<String> {
    env::var(name).map_err(|_| format!("set {name} to run the live cluster tests").into())
}

fn live_cluster() -> TestResult<(KubernetesProvider, Namespace)> {
    let namespace = variable("STUDIO_LIVE_NAMESPACE")?;
    let settings = KubernetesSettings {
        base_url: Url::parse(&variable("STUDIO_LIVE_BASE_URL")?)?,
        kubernetes_path: variable("STUDIO_LIVE_KUBERNETES_PATH")?,
        token_file: PathBuf::new().into(),
        namespaces: vec![namespace.clone()],
        gpu_namespaces: Vec::new(),
        gpu_resources: variable("STUDIO_LIVE_GPU_RESOURCES")?
            .split(',')
            .map(|resource| resource.trim().to_owned())
            .collect(),
    };
    let provider = settings.connect_with(SecretString::new(variable("STUDIO_LIVE_TOKEN")?))?;
    Ok((provider, Namespace::new(namespace)?))
}

#[tokio::test]
async fn live_cluster_lists_gpu_nodes_within_their_capacity() -> TestResult {
    let (provider, _) = live_cluster()?;

    let nodes = provider.gpu_nodes(&[]).await?.nodes;

    assert!(
        !nodes.is_empty(),
        "no node advertises a configured GPU resource"
    );
    assert!(
        nodes
            .iter()
            .flat_map(|node| &node.gpus)
            .all(|gpu| gpu.allocatable <= gpu.capacity)
    );
    Ok(())
}

#[tokio::test]
async fn live_namespace_lists_and_reads_studio_workloads() -> TestResult {
    let (provider, namespace) = live_cluster()?;

    provider.list_workloads(&namespace, &Labels::new()).await?;
    let absent = provider
        .workload(&namespace, &WorkloadName::new("studio-live-check-absent")?)
        .await?;

    assert_eq!(absent, None);
    Ok(())
}

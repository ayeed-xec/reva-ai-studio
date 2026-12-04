pub mod fake_api;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use studio_auth::secret::SecretString;
use studio_cluster::kubernetes::{KubernetesProvider, KubernetesSettings};
use studio_compute::labels::Labels;
use studio_compute::names::{
    ImageRef, LabelKey, LabelValue, Namespace, ResourceName, WorkloadName,
};
use studio_compute::workload::{GpuRequest, WorkloadKind, WorkloadSpec};
use studio_ports::gpu::NodeName;

use fake_api::{API_PATH, FakeKubernetes};

pub type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub const TOKEN: &str = "fixture-service-token";
pub const NAMESPACE: &str = "reva-finetune";
pub const BOOKING: &str = "studio.reva.edu.in/booking";
pub const USER: &str = "studio.reva.edu.in/user";
pub const MIG: &str = "nvidia.com/mig-2g.48gb";

pub fn fixture(name: &str) -> TestResult<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/kubernetes")
        .join(name);
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

pub fn settings(fake: &FakeKubernetes) -> KubernetesSettings {
    KubernetesSettings {
        base_url: fake.base.clone(),
        kubernetes_path: API_PATH.to_owned(),
        token_file: PathBuf::from("/etc/reva-studio/rancher_token").into(),
        namespaces: vec![NAMESPACE.to_owned(), "reva-notebooks".to_owned()],
        gpu_namespaces: vec!["llm-serving".to_owned()],
        gpu_resources: vec!["nvidia.com/gpu".to_owned(), MIG.to_owned()],
    }
}

pub fn provider(fake: &FakeKubernetes) -> TestResult<KubernetesProvider> {
    Ok(settings(fake).connect_with(SecretString::new(TOKEN))?)
}

pub fn booked(name: &str, kind: WorkloadKind, booking: &str) -> TestResult<WorkloadSpec> {
    Ok(WorkloadSpec {
        namespace: Namespace::new(NAMESPACE)?,
        name: WorkloadName::new(name)?,
        kind,
        image: ImageRef::new("registry.example.org/reva/session:1.0")?,
        command: vec!["start-notebook.sh".to_owned()],
        labels: Labels::new()
            .with(LabelKey::new(BOOKING)?, LabelValue::new(booking)?)
            .with(LabelKey::new(USER)?, LabelValue::new("u-0418")?),
        gpu: Some(GpuRequest {
            resource: ResourceName::new(MIG)?,
            count: 1.try_into()?,
        }),
        pinned_node: Some(NodeName::new("gpu-researcher-01")?),
        memory_mib: 16_384.try_into()?,
        env: BTreeMap::new(),
        volumes: Vec::new(),
        deadline: None,
    })
}

pub fn by_booking(booking: &str) -> TestResult<Labels> {
    Ok(Labels::new().with(LabelKey::new(BOOKING)?, LabelValue::new(booking)?))
}

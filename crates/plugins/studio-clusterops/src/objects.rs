use std::collections::BTreeMap;

use serde::Deserialize;

const DAEMON_SET: &str = "DaemonSet";
const MIRROR_POD: &str = "kubernetes.io/config.mirror";
const FINISHED: [&str; 2] = ["Succeeded", "Failed"];

pub(crate) type Quantities = BTreeMap<String, String>;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Meta {
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) namespace: String,
    #[serde(default)]
    pub(crate) uid: String,
    pub(crate) creation_timestamp: Option<String>,
    #[serde(default)]
    pub(crate) labels: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) annotations: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) owner_references: Vec<Owner>,
    pub(crate) deletion_timestamp: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Owner {
    pub(crate) kind: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Condition {
    #[serde(rename = "type")]
    pub(crate) kind: String,
    pub(crate) status: String,
}

impl Condition {
    pub(crate) fn holds(&self) -> bool {
        self.status == "True"
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct Node {
    pub(crate) metadata: Meta,
    #[serde(default)]
    pub(crate) spec: NodeSpec,
    #[serde(default)]
    pub(crate) status: NodeStatus,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct NodeSpec {
    #[serde(default)]
    pub(crate) unschedulable: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NodeStatus {
    #[serde(default)]
    pub(crate) allocatable: Quantities,
    #[serde(default)]
    pub(crate) conditions: Vec<Condition>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Pod {
    pub(crate) metadata: Meta,
    #[serde(default)]
    pub(crate) spec: PodSpec,
    #[serde(default)]
    pub(crate) status: PodStatus,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PodSpec {
    pub(crate) node_name: Option<String>,
    #[serde(default)]
    pub(crate) containers: Vec<Container>,
    #[serde(default)]
    pub(crate) volumes: Vec<Volume>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Volume {
    pub(crate) persistent_volume_claim: Option<ClaimSource>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ClaimSource {
    pub(crate) claim_name: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Container {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) resources: Resources,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Resources {
    #[serde(default)]
    pub(crate) limits: Quantities,
    #[serde(default)]
    pub(crate) requests: Quantities,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PodStatus {
    pub(crate) phase: Option<String>,
    pub(crate) reason: Option<String>,
    #[serde(default)]
    pub(crate) container_statuses: Vec<ContainerStatus>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ContainerStatus {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) ready: bool,
    #[serde(default)]
    pub(crate) restart_count: u32,
    #[serde(default)]
    pub(crate) state: ContainerState,
    #[serde(default)]
    pub(crate) last_state: ContainerState,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ContainerState {
    pub(crate) waiting: Option<StateDetail>,
    pub(crate) terminated: Option<StateDetail>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct StateDetail {
    pub(crate) reason: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Event {
    #[serde(default)]
    pub(crate) reason: String,
    #[serde(default)]
    pub(crate) message: String,
    #[serde(rename = "type", default)]
    pub(crate) kind: String,
    pub(crate) count: Option<u32>,
    pub(crate) last_timestamp: Option<String>,
    #[serde(rename = "eventTime")]
    pub(crate) recorded_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Deployment {
    pub(crate) metadata: Meta,
    #[serde(default)]
    pub(crate) spec: DeploymentSpec,
    #[serde(default)]
    pub(crate) status: DeploymentStatus,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct DeploymentSpec {
    pub(crate) replicas: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeploymentStatus {
    #[serde(default)]
    pub(crate) ready_replicas: u32,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Namespace {
    pub(crate) metadata: Meta,
}

impl Pod {
    pub(crate) fn is_finished(&self) -> bool {
        self.status
            .phase
            .as_deref()
            .is_some_and(|phase| FINISHED.contains(&phase))
    }

    pub(crate) fn stays_on_its_server(&self) -> bool {
        self.metadata.annotations.contains_key(MIRROR_POD)
            || self
                .metadata
                .owner_references
                .iter()
                .any(|owner| owner.kind == DAEMON_SET)
    }

    pub(crate) fn wants(&self, resource: &str) -> u32 {
        self.spec
            .containers
            .iter()
            .filter_map(|container| {
                container
                    .resources
                    .limits
                    .get(resource)
                    .or_else(|| container.resources.requests.get(resource))
            })
            .filter_map(|count| count.parse::<u32>().ok())
            .fold(0, u32::saturating_add)
    }

    pub(crate) fn claims(&self) -> impl Iterator<Item = &str> {
        self.spec
            .volumes
            .iter()
            .filter_map(|volume| volume.persistent_volume_claim.as_ref())
            .map(|claim| claim.claim_name.as_str())
    }

    pub(crate) fn restarts(&self) -> u32 {
        self.status
            .container_statuses
            .iter()
            .map(|status| status.restart_count)
            .fold(0, u32::saturating_add)
    }
}

pub(crate) fn whole_count(quantities: &Quantities, resource: &str) -> u32 {
    quantities
        .get(resource)
        .and_then(|count| count.parse().ok())
        .unwrap_or(0)
}

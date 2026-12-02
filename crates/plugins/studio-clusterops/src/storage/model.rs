use std::collections::BTreeMap;

use serde::Deserialize;

use crate::objects::{Meta, Quantities, Resources};

#[derive(Debug, Deserialize)]
pub(super) struct Claim {
    pub(super) metadata: Meta,
    #[serde(default)]
    pub(super) spec: ClaimSpec,
    #[serde(default)]
    pub(super) status: ClaimStatus,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ClaimSpec {
    pub(super) volume_name: Option<String>,
    #[serde(default)]
    pub(super) resources: Resources,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct ClaimStatus {
    pub(super) phase: Option<String>,
    #[serde(default)]
    pub(super) capacity: Quantities,
}

#[derive(Debug, Deserialize)]
pub(super) struct Volume {
    pub(super) metadata: Meta,
    #[serde(default)]
    pub(super) spec: VolumeSpec,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct VolumeSpec {
    pub(super) persistent_volume_reclaim_policy: Option<String>,
    pub(super) csi: Option<Csi>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Csi {
    pub(super) driver: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct LonghornNode {
    pub(super) metadata: Meta,
    #[serde(default)]
    pub(super) status: LonghornNodeStatus,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LonghornNodeStatus {
    #[serde(default)]
    pub(super) disk_status: BTreeMap<String, Disk>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Disk {
    #[serde(default)]
    pub(super) storage_available: u64,
    #[serde(default)]
    pub(super) storage_maximum: u64,
}

#[derive(Debug, Deserialize)]
pub(super) struct LonghornVolume {
    pub(super) metadata: Meta,
    #[serde(default)]
    pub(super) status: LonghornVolumeStatus,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LonghornVolumeStatus {
    #[serde(default)]
    pub(super) kubernetes_status: KubernetesStatus,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct KubernetesStatus {
    #[serde(default)]
    pub(super) workloads_status: Vec<Workload>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Workload {
    #[serde(default)]
    pub(super) pod_name: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct LonghornSnapshot {
    #[serde(default)]
    pub(super) spec: SnapshotSpec,
    #[serde(default)]
    pub(super) status: SnapshotStatus,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct SnapshotSpec {
    #[serde(default)]
    pub(super) volume: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SnapshotStatus {
    pub(super) creation_time: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Usage {
    pub(super) data: UsageData,
}

#[derive(Debug, Deserialize)]
pub(super) struct UsageData {
    #[serde(default)]
    pub(super) result: Vec<Sample>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Sample {
    #[serde(default)]
    pub(super) metric: BTreeMap<String, String>,
    #[serde(default)]
    pub(super) value: Vec<serde_json::Value>,
}

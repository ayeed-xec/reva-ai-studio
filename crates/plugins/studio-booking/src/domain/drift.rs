use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use studio_compute::names::{Namespace, ResourceName, WorkloadName};
use studio_compute::node::GpuNode;
use studio_compute::workload::Workload;
use studio_ports::gpu::NodeName;
use uuid::Uuid;

use super::names::{BookingId, SliceId};
use super::slice::{BOOKING_LABEL, Slice};

const EXPERIMENT_LABEL: &str = "studio.reva.edu.in/experiment";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "booking_drift_kind", rename_all = "snake_case")]
pub enum DriftKind {
    UnadvertisedSlices,
    UnbookedWorkload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drift {
    UnadvertisedSlices {
        node: NodeName,
        resource: ResourceName,
        advertised: u32,
        slices: Vec<SliceId>,
    },
    UnbookedWorkload {
        namespace: Namespace,
        name: WorkloadName,
        node: Option<NodeName>,
        resource: ResourceName,
        slices: Vec<SliceId>,
    },
}

impl Drift {
    pub fn kind(&self) -> DriftKind {
        match self {
            Self::UnadvertisedSlices { .. } => DriftKind::UnadvertisedSlices,
            Self::UnbookedWorkload { .. } => DriftKind::UnbookedWorkload,
        }
    }

    pub fn key(&self) -> String {
        match self {
            Self::UnadvertisedSlices { node, resource, .. } => {
                format!("unadvertised:{node}:{resource}")
            }
            Self::UnbookedWorkload {
                namespace, name, ..
            } => format!("workload:{namespace}/{name}"),
        }
    }

    pub fn slices(&self) -> &[SliceId] {
        match self {
            Self::UnadvertisedSlices { slices, .. } | Self::UnbookedWorkload { slices, .. } => {
                slices
            }
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Self::UnadvertisedSlices {
                node,
                resource,
                advertised,
                slices,
            } => format!(
                "{node} advertises {advertised} {resource}, but slices {} are configured on it. Check the node's GPU partitioning or the GPU shares in the server configuration file (ask IT to change it).",
                joined(slices)
            ),
            Self::UnbookedWorkload {
                namespace,
                name,
                node,
                resource,
                ..
            } => format!(
                "Workload {namespace}/{name} holds {resource}{} without a booking. REVA AI Studio did not start it and leaves it running; stop it in the cluster if it should not be there.",
                node.as_ref()
                    .map(|node| format!(" on {node}"))
                    .unwrap_or_default()
            ),
        }
    }
}

pub fn find_drift(
    slices: &[Slice],
    nodes: &[GpuNode],
    workloads: &[Workload],
    known: &BTreeSet<BookingId>,
) -> Vec<Drift> {
    let mut drift = unadvertised(slices, nodes);
    drift.extend(
        workloads
            .iter()
            .filter_map(|workload| unbooked(slices, workload, known)),
    );
    drift
}

fn unadvertised(slices: &[Slice], nodes: &[GpuNode]) -> Vec<Drift> {
    let mut sites: BTreeMap<(&NodeName, &ResourceName), Vec<SliceId>> = BTreeMap::new();
    for slice in slices {
        sites
            .entry((&slice.node, &slice.resource))
            .or_default()
            .push(slice.id.clone());
    }
    sites
        .into_iter()
        .filter_map(|((node, resource), slices)| {
            let advertised = advertised(nodes, node, resource);
            let configured = u32::try_from(slices.len()).unwrap_or(u32::MAX);
            (configured > advertised).then(|| Drift::UnadvertisedSlices {
                node: node.clone(),
                resource: resource.clone(),
                advertised,
                slices,
            })
        })
        .collect()
}

fn advertised(nodes: &[GpuNode], node: &NodeName, resource: &ResourceName) -> u32 {
    nodes
        .iter()
        .filter(|listed| listed.name == *node && listed.schedulable)
        .flat_map(|listed| &listed.gpus)
        .filter(|gpu| gpu.resource == *resource)
        .map(|gpu| gpu.capacity)
        .sum()
}

fn unbooked(slices: &[Slice], workload: &Workload, known: &BTreeSet<BookingId>) -> Option<Drift> {
    if queued(workload) {
        return None;
    }
    let gpu = workload.spec.gpu.as_ref()?;
    let node = workload
        .scheduled_on
        .as_ref()
        .or(workload.spec.pinned_node.as_ref());
    let held: Vec<SliceId> = slices
        .iter()
        .filter(|slice| {
            slice.resource == gpu.resource && node.is_none_or(|node| slice.node == *node)
        })
        .map(|slice| slice.id.clone())
        .collect();
    if held.is_empty() || booked(workload).is_some_and(|booking| known.contains(&booking)) {
        return None;
    }
    Some(Drift::UnbookedWorkload {
        namespace: workload.spec.namespace.clone(),
        name: workload.spec.name.clone(),
        node: node.cloned(),
        resource: gpu.resource.clone(),
        slices: held,
    })
}

fn queued(workload: &Workload) -> bool {
    workload
        .spec
        .labels
        .iter()
        .any(|(key, value)| key.as_str() == EXPERIMENT_LABEL && !value.as_str().is_empty())
}

pub fn booked(workload: &Workload) -> Option<BookingId> {
    workload
        .spec
        .labels
        .iter()
        .find(|(key, _)| key.as_str() == BOOKING_LABEL)
        .and_then(|(_, value)| Uuid::try_parse(value.as_str()).ok())
        .map(BookingId::from_uuid)
}

fn joined(slices: &[SliceId]) -> String {
    slices
        .iter()
        .map(SliceId::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

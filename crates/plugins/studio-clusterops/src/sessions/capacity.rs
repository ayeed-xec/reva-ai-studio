use std::collections::BTreeMap;
use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use studio_cluster::kubernetes::{ClusterError, Kind};
use studio_compute::finetune::{FinetuneSettings, NODE_LABEL, SessionPod, offload_use};

use super::{NAMESPACE, POD_PREFIX, SETTINGS_MAP, read_map};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::nodes::ACTIVE_PODS;
use crate::objects::{Node, Pod, whole_count};
use crate::serving::NAMESPACE as INFERENCE_NAMESPACE;
use crate::storage::{CAPACITY_BYTES, USED_BYTES, volume_stat};

const RESEARCHER_SERVERS: &str = "reva.miphi.ai/workload=researcher";
const BOOKING_LABEL: &str = "studio.reva.edu.in/booking";
const DASHBOARD_SEARCH: &str = "dashboards?query=NVMe%20Offload";

#[derive(Debug, Serialize)]
pub(crate) struct Capacity {
    sessions: SessionUse,
    slices: SliceSplit,
    drives: Vec<Drive>,
    dashboard: String,
}

#[derive(Debug, Serialize)]
struct SessionUse {
    total: usize,
    in_use: usize,
    free: usize,
    holders: Vec<Holder>,
    without_slot: Vec<String>,
}

#[derive(Debug, Serialize)]
struct Holder {
    slot: String,
    user: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct SliceSplit {
    servers: Vec<String>,
    total: u32,
    researcher_model: u32,
    bookings: u32,
    aidaptiv: u32,
    other: u32,
    free: u32,
}

#[derive(Debug, Serialize)]
struct Drive {
    claim: String,
    used_bytes: Option<u64>,
    capacity_bytes: Option<u64>,
}

pub(crate) async fn capacity(
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<Capacity>, ConsoleFailure> {
    let settings = FinetuneSettings {
        values: read_map(&console, SETTINGS_MAP).await?.unwrap_or_default(),
        template: None,
    };
    let pods: Vec<Pod> = console
        .cluster
        .list(Kind::PODS, Some(NAMESPACE), &[])
        .await?;
    let sessions: Vec<SessionPod> = pods
        .iter()
        .filter(|pod| pod.metadata.name.starts_with(POD_PREFIX))
        .map(session_pod)
        .collect();
    let slots = settings.offload_slots();
    let usage = offload_use(&slots, &sessions);
    let servers: Vec<Node> = console
        .cluster
        .list(
            Kind::NODES,
            None,
            &[(
                "labelSelector",
                settings.value(NODE_LABEL).unwrap_or(RESEARCHER_SERVERS),
            )],
        )
        .await?;
    let running: Vec<Pod> = console
        .cluster
        .list(Kind::PODS, None, &[("fieldSelector", ACTIVE_PODS)])
        .await?;
    Ok(Json(Capacity {
        sessions: SessionUse {
            total: usage.total(),
            in_use: usage.running.len(),
            free: usage.free(),
            without_slot: usage
                .without_slot()
                .into_iter()
                .map(str::to_owned)
                .collect(),
            holders: usage
                .slots
                .into_iter()
                .map(|slot| Holder {
                    slot: slot.slot,
                    user: slot.user,
                })
                .collect(),
        },
        slices: split_slices(&console.gpu_resources, &servers, &running),
        drives: drives(&console, &slots).await,
        dashboard: dashboard(&console),
    }))
}

fn session_pod(pod: &Pod) -> SessionPod {
    SessionPod {
        name: pod.metadata.name.clone(),
        claims: pod.claims().map(str::to_owned).collect(),
        finished: pod.is_finished(),
        stopping: pod.metadata.deletion_timestamp.is_some(),
    }
}

pub(crate) fn split_slices(resources: &[String], servers: &[Node], pods: &[Pod]) -> SliceSplit {
    let names: Vec<&str> = servers
        .iter()
        .map(|server| server.metadata.name.as_str())
        .collect();
    let mut split = SliceSplit {
        servers: names.iter().map(|name| (*name).to_owned()).collect(),
        total: servers
            .iter()
            .flat_map(|server| {
                resources
                    .iter()
                    .map(|resource| whole_count(&server.status.allocatable, resource))
            })
            .fold(0, u32::saturating_add),
        ..SliceSplit::default()
    };
    for pod in pods.iter().filter(|pod| {
        !pod.is_finished()
            && pod
                .spec
                .node_name
                .as_deref()
                .is_some_and(|node| names.contains(&node))
    }) {
        let held = resources
            .iter()
            .map(|resource| pod.wants(resource))
            .fold(0, u32::saturating_add);
        let bucket = if pod.metadata.namespace == INFERENCE_NAMESPACE {
            &mut split.researcher_model
        } else if pod.metadata.namespace == NAMESPACE && pod.metadata.name.starts_with(POD_PREFIX) {
            &mut split.aidaptiv
        } else if pod.metadata.labels.contains_key(BOOKING_LABEL) {
            &mut split.bookings
        } else {
            &mut split.other
        };
        *bucket = bucket.saturating_add(held);
    }
    let used = [
        split.researcher_model,
        split.bookings,
        split.aidaptiv,
        split.other,
    ]
    .into_iter()
    .fold(0, u32::saturating_add);
    split.free = split.total.saturating_sub(used);
    split
}

async fn drives(console: &Console, slots: &[String]) -> Vec<Drive> {
    let used = reported(volume_stat(console, USED_BYTES).await);
    let size = reported(volume_stat(console, CAPACITY_BYTES).await);
    slots
        .iter()
        .map(|slot| {
            let key = (NAMESPACE.to_owned(), slot.clone());
            Drive {
                claim: slot.clone(),
                used_bytes: used.get(&key).copied(),
                capacity_bytes: size.get(&key).copied(),
            }
        })
        .collect()
}

fn reported(
    figures: Result<BTreeMap<(String, String), u64>, ClusterError>,
) -> BTreeMap<(String, String), u64> {
    figures
        .inspect_err(|error| tracing::warn!(%error, "the offload drive figures could not be read"))
        .unwrap_or_default()
}

fn dashboard(console: &Console) -> String {
    console.offload_dashboard.as_ref().map_or_else(
        || {
            console
                .grafana_url
                .join(DASHBOARD_SEARCH)
                .unwrap_or_else(|_| console.grafana_url.clone())
                .to_string()
        },
        ToString::to_string,
    )
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const SHARE: &str = "nvidia.com/mig-2g.48gb";

    fn pod(
        namespace: &str,
        name: &str,
        node: &str,
        labels: &Value,
    ) -> Result<Pod, serde_json::Error> {
        serde_json::from_value(json!({
            "metadata": { "name": name, "namespace": namespace, "labels": labels },
            "spec": {
                "nodeName": node,
                "containers": [{ "name": "main", "resources": { "limits": { SHARE: "1" } } }],
            },
            "status": { "phase": "Running" },
        }))
    }

    fn server(name: &str, shares: u32) -> Result<Node, serde_json::Error> {
        serde_json::from_value(json!({
            "metadata": { "name": name },
            "status": { "allocatable": { SHARE: shares.to_string(), "nvidia.com/gpu": "0" } },
        }))
    }

    #[test]
    fn splits_the_researcher_server_shares_by_who_holds_them() -> Result<(), serde_json::Error> {
        let resources = [SHARE.to_owned(), "nvidia.com/gpu".to_owned()];
        let pods = [
            pod("reva-inference", "researcher-llm-0", "worker-1", &json!({}))?,
            pod(
                "reva-finetune",
                "booking-1",
                "worker-1",
                &json!({ BOOKING_LABEL: "b1" }),
            )?,
            pod("reva-finetune", "aidaptiv-priya", "worker-1", &json!({}))?,
            pod("reva-finetune", "aidaptiv-ravi", "worker-2", &json!({}))?,
            pod(
                "reva-finetune",
                "booking-2",
                "worker-2",
                &json!({ BOOKING_LABEL: "b2" }),
            )?,
        ];

        let split = split_slices(&resources, &[server("worker-1", 4)?], &pods);

        assert_eq!(
            split,
            SliceSplit {
                servers: vec!["worker-1".to_owned()],
                total: 4,
                researcher_model: 1,
                bookings: 1,
                aidaptiv: 1,
                other: 0,
                free: 1,
            }
        );
        Ok(())
    }

    #[test]
    fn nothing_is_free_when_more_is_asked_than_the_server_has() -> Result<(), serde_json::Error> {
        let resources = [SHARE.to_owned()];
        let pods = [
            pod("reva-inference", "researcher-llm-0", "worker-1", &json!({}))?,
            pod("default", "someone-else", "worker-1", &json!({}))?,
            pod("default", "another", "worker-1", &json!({}))?,
        ];

        let split = split_slices(&resources, &[server("worker-1", 2)?], &pods);

        assert_eq!(split.other, 2);
        assert_eq!(split.free, 0);
        Ok(())
    }

    #[test]
    fn no_researcher_server_means_no_shares() {
        let split = split_slices(&[SHARE.to_owned()], &[], &[]);

        assert_eq!(split, SliceSplit::default());
    }
}

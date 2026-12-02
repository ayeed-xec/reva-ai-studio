use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use serde_json::{Value, json};
use studio_cluster::kubernetes::{Kind, ObjectRef};
use time::OffsetDateTime;

use crate::actions::{Draft, Refusal, Target, Work};
use crate::config::Console;
use crate::error::ConsoleFailure;

const GIGABYTE: u64 = 1_073_741_824;

#[derive(Debug, Serialize)]
pub(crate) struct VolumeView {
    namespace: String,
    name: String,
    claim: Option<String>,
    size_gb: Option<u64>,
    attached: bool,
    healthy: bool,
    used_by: Vec<String>,
    snapshots: usize,
    last_snapshot: Option<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Volumes {
    volumes: Vec<VolumeView>,
}

pub(crate) async fn volumes(
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<Volumes>, ConsoleFailure> {
    let volumes: Vec<Value> = console
        .cluster
        .list(Kind::LONGHORN_VOLUMES, None, &[])
        .await?;
    let snapshots: Vec<Value> = console
        .cluster
        .list(Kind::LONGHORN_SNAPSHOTS, None, &[])
        .await?;
    Ok(Json(Volumes {
        volumes: volumes
            .iter()
            .map(|volume| {
                let name = volume["metadata"]["name"].as_str().unwrap_or_default();
                let taken: Vec<&str> = snapshots
                    .iter()
                    .filter(|snapshot| snapshot["spec"]["volume"] == name)
                    .filter_map(|snapshot| {
                        snapshot["status"]["creationTime"]
                            .as_str()
                            .or_else(|| snapshot["metadata"]["creationTimestamp"].as_str())
                    })
                    .collect();
                view(
                    volume,
                    taken.len(),
                    taken.iter().max().map(|at| (*at).to_owned()),
                )
            })
            .collect(),
    }))
}

fn view(volume: &Value, snapshots: usize, last_snapshot: Option<String>) -> VolumeView {
    let kubernetes = &volume["status"]["kubernetesStatus"];
    VolumeView {
        namespace: volume["metadata"]["namespace"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        name: volume["metadata"]["name"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        claim: kubernetes["pvcName"]
            .as_str()
            .filter(|claim| !claim.is_empty())
            .map(|claim| match kubernetes["namespace"].as_str() {
                Some(namespace) if !namespace.is_empty() => format!("{namespace}/{claim}"),
                _ => claim.to_owned(),
            }),
        size_gb: size(&volume["spec"]["size"]).map(|bytes| bytes / GIGABYTE),
        attached: volume["status"]["state"] == "attached",
        healthy: volume["status"]["robustness"] == "healthy",
        used_by: kubernetes["workloadsStatus"]
            .as_array()
            .map(|workloads| {
                workloads
                    .iter()
                    .filter_map(|workload| workload["podName"].as_str())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        snapshots,
        last_snapshot,
    }
}

fn size(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

pub(crate) async fn snapshot(
    console: &Console,
    namespace: &str,
    volume: &str,
    now: OffsetDateTime,
) -> Result<Draft, ConsoleFailure> {
    let found: Value = console
        .cluster
        .get(ObjectRef {
            kind: Kind::LONGHORN_VOLUMES,
            namespace: Some(namespace),
            name: volume,
        })
        .await?
        .ok_or_else(|| {
            ConsoleFailure::Missing(format!(
                "There is no volume named {volume}. Reload the Backups page."
            ))
        })?;
    let current = view(&found, 0, None);
    if !current.attached {
        return Err(Refusal::NotAllowed(format!(
            "{volume} is not attached to any program, and a snapshot can only be taken of an attached volume. Its contents are not changing now; for a copy outside the cluster follow the runbook Back up a volume off the cluster."
        ))
        .into());
    }
    let name = format!("{volume}-studio-{}", now.unix_timestamp());
    let claim = current
        .claim
        .as_deref()
        .map_or_else(String::new, |claim| format!(" ({claim})"));
    Ok(Draft {
        summary: format!("Take a snapshot of {volume}"),
        impact: vec![
            format!(
                "Saves what is on {volume}{claim} now, inside the cluster, so it can be put back if data is deleted by mistake."
            ),
            "People using the volume are not interrupted.".to_owned(),
            "A snapshot is kept with the volume and is lost if the volume is deleted. For a copy outside the cluster, follow the runbook Back up a volume off the cluster.".to_owned(),
        ],
        before: json!({ "volume": volume, "attached": true }),
        patch: json!({
            "apiVersion": "longhorn.io/v1beta2",
            "kind": "Snapshot",
            "metadata": { "name": name, "namespace": namespace },
            "spec": { "volume": volume, "createSnapshot": true },
        }),
        evict: Vec::new(),
        target: Target {
            kind: Some(Kind::LONGHORN_SNAPSHOTS),
            namespace: Some(namespace.to_owned()),
            name,
        },
        work: Work::Create,
    })
}

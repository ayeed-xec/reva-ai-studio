use std::sync::Arc;

use axum::extract::Path;
use axum::{Extension, Json};
use serde::Serialize;
use studio_cluster::kubernetes::{Kind, ObjectRef};

use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::objects::{Node, Pod, whole_count};
use crate::troubleshoot::{Health, diagnose};

pub(crate) const ACTIVE_PODS: &str = "status.phase!=Succeeded,status.phase!=Failed";

#[derive(Debug, Serialize)]
pub(crate) struct GpuUse {
    resource: String,
    label: String,
    total: u32,
    in_use: u32,
}

#[derive(Debug, Serialize)]
pub(crate) struct Server {
    name: String,
    group: Option<String>,
    ready: bool,
    takes_new_work: bool,
    warnings: Vec<&'static str>,
    gpus: Vec<GpuUse>,
    programs: usize,
}

#[derive(Debug, Serialize)]
pub(crate) struct ServerList {
    servers: Vec<Server>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ProgramOnServer {
    namespace: String,
    name: String,
    health: Health,
    gpus: u32,
    moves_when_emptied: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct ServerDetail {
    #[serde(flatten)]
    server: Server,
    running: Vec<ProgramOnServer>,
}

pub(crate) async fn servers(
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<ServerList>, ConsoleFailure> {
    let nodes: Vec<Node> = console.cluster.list(Kind::NODES, None, &[]).await?;
    let pods: Vec<Pod> = console
        .cluster
        .list(Kind::PODS, None, &[("fieldSelector", ACTIVE_PODS)])
        .await?;
    let servers = nodes
        .iter()
        .map(|node| {
            let here: Vec<&Pod> = pods
                .iter()
                .filter(|pod| pod.spec.node_name.as_deref() == Some(node.metadata.name.as_str()))
                .collect();
            server(&console, node, &here)
        })
        .collect();
    Ok(Json(ServerList { servers }))
}

pub(crate) async fn server_detail(
    Extension(console): Extension<Arc<Console>>,
    Path(name): Path<String>,
) -> Result<Json<ServerDetail>, ConsoleFailure> {
    let node = node(&console, &name).await?;
    let pods = pods_on(&console, &name).await?;
    let here: Vec<&Pod> = pods.iter().collect();
    Ok(Json(ServerDetail {
        server: server(&console, &node, &here),
        running: pods
            .iter()
            .map(|pod| ProgramOnServer {
                namespace: pod.metadata.namespace.clone(),
                name: pod.metadata.name.clone(),
                health: diagnose(pod).health,
                gpus: console
                    .gpu_resources
                    .iter()
                    .map(|resource| pod.wants(resource))
                    .fold(0, u32::saturating_add),
                moves_when_emptied: !pod.stays_on_its_server(),
            })
            .collect(),
    }))
}

pub(crate) async fn node(console: &Console, name: &str) -> Result<Node, ConsoleFailure> {
    console
        .cluster
        .get(ObjectRef {
            kind: Kind::NODES,
            namespace: None,
            name,
        })
        .await?
        .ok_or_else(|| {
            ConsoleFailure::Missing(format!(
                "There is no server named {name}. Reload the Servers page to see the current list."
            ))
        })
}

pub(crate) async fn pods_on(console: &Console, name: &str) -> Result<Vec<Pod>, ConsoleFailure> {
    let selector = format!("spec.nodeName={name},{ACTIVE_PODS}");
    Ok(console
        .cluster
        .list(Kind::PODS, None, &[("fieldSelector", selector.as_str())])
        .await?)
}

fn server(console: &Console, node: &Node, pods: &[&Pod]) -> Server {
    let condition = |kind: &str| {
        node.status
            .conditions
            .iter()
            .any(|condition| condition.kind == kind && condition.holds())
    };
    Server {
        name: node.metadata.name.clone(),
        group: node.metadata.labels.get(&console.pool_label).cloned(),
        ready: condition("Ready"),
        takes_new_work: !node.spec.unschedulable,
        warnings: [
            ("MemoryPressure", "Running short of memory"),
            ("DiskPressure", "Running short of disk space"),
            ("PIDPressure", "Running too many processes"),
            ("NetworkUnavailable", "Its network is not set up"),
        ]
        .into_iter()
        .filter(|(kind, _)| condition(kind))
        .map(|(_, warning)| warning)
        .collect(),
        gpus: console
            .gpu_resources
            .iter()
            .filter_map(|resource| {
                let total = whole_count(&node.status.allocatable, resource);
                (total > 0).then(|| GpuUse {
                    resource: resource.clone(),
                    label: gpu_label(resource),
                    total,
                    in_use: pods
                        .iter()
                        .map(|pod| pod.wants(resource))
                        .fold(0, u32::saturating_add),
                })
            })
            .collect(),
        programs: pods.len(),
    }
}

pub(crate) fn gpu_label(resource: &str) -> String {
    let memory = resource
        .rsplit_once('.')
        .map(|(_, size)| size)
        .and_then(|size| size.strip_suffix("gb"))
        .filter(|size| !size.is_empty() && size.bytes().all(|byte| byte.is_ascii_digit()));
    match memory {
        Some(gigabytes) if resource.contains("/mig-") => format!("GPU share ({gigabytes} GB)"),
        _ if resource.ends_with("/gpu") => "Whole GPU".to_owned(),
        _ => resource.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::gpu_label;

    #[test]
    fn names_gpu_shares_by_their_memory_and_whole_gpus_plainly() {
        assert_eq!(gpu_label("nvidia.com/mig-2g.48gb"), "GPU share (48 GB)");
        assert_eq!(gpu_label("nvidia.com/gpu"), "Whole GPU");
        assert_eq!(gpu_label("example.com/fpga"), "example.com/fpga");
    }
}

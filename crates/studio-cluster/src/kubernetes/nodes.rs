use std::collections::{BTreeMap, BTreeSet};

use studio_compute::names::ResourceName;
use studio_compute::node::{GpuNode, GpuResource};
use studio_compute::provider::ComputeError;
use studio_ports::gpu::NodeName;

use super::objects::{Container, Node, Pod};
use super::quantity;

type Usage<'a> = BTreeMap<(&'a str, &'a str), u32>;

pub fn gpu_nodes(
    nodes: &[Node],
    pods: &[Pod],
    resources: &BTreeSet<ResourceName>,
) -> Result<Vec<GpuNode>, ComputeError> {
    let usage = usage(pods, resources)?;
    nodes
        .iter()
        .filter_map(|node| gpu_node(node, resources, &usage).transpose())
        .collect()
}

fn gpu_node(
    node: &Node,
    resources: &BTreeSet<ResourceName>,
    usage: &Usage<'_>,
) -> Result<Option<GpuNode>, ComputeError> {
    let name = node.metadata.name.as_str();
    let status = &node.status;
    let mut gpus = resources
        .iter()
        .filter(|resource| status.capacity.contains_key(resource.as_str()))
        .map(|resource| {
            let amount = |quantity: Option<&String>| {
                quantity.map_or(Ok(0), |quantity| {
                    quantity::count(quantity).ok_or_else(|| {
                        unreadable(format!(
                            "node `{name}` reports `{quantity}` of {resource}, which is not a whole number"
                        ))
                    })
                })
            };
            Ok(GpuResource {
                resource: resource.clone(),
                capacity: amount(status.capacity.get(resource.as_str()))?,
                allocatable: amount(status.allocatable.get(resource.as_str()))?,
                in_use: usage
                    .get(&(name, resource.as_str()))
                    .copied()
                    .unwrap_or(0),
            })
        })
        .collect::<Result<Vec<_>, ComputeError>>()?;
    gpus.retain(|gpu| gpu.capacity > 0);
    if gpus.is_empty() {
        return Ok(None);
    }
    Ok(Some(GpuNode {
        name: NodeName::new(name).map_err(unreadable)?,
        schedulable: !node.spec.unschedulable
            && status
                .conditions
                .iter()
                .any(|condition| condition.holds("Ready")),
        gpus,
    }))
}

fn usage<'a>(
    pods: &'a [Pod],
    resources: &'a BTreeSet<ResourceName>,
) -> Result<Usage<'a>, ComputeError> {
    let mut usage = Usage::new();
    for pod in pods {
        let Some(node) = pod.spec.node_name.as_deref() else {
            continue;
        };
        for resource in resources {
            let demand = demand(pod, resource.as_str())?;
            if demand > 0 {
                let held = usage.entry((node, resource.as_str())).or_insert(0);
                *held = held.saturating_add(demand);
            }
        }
    }
    Ok(usage)
}

fn demand(pod: &Pod, resource: &str) -> Result<u32, ComputeError> {
    let each = |containers: &[Container]| {
        containers
            .iter()
            .map(|container| requested(pod, container, resource))
            .collect::<Result<Vec<u32>, ComputeError>>()
    };
    let running = each(&pod.spec.containers)?
        .into_iter()
        .fold(0, u32::saturating_add);
    let starting = each(&pod.spec.init_containers)?
        .into_iter()
        .max()
        .unwrap_or(0);
    Ok(running.max(starting))
}

fn requested(pod: &Pod, container: &Container, resource: &str) -> Result<u32, ComputeError> {
    let resources = &container.resources;
    resources
        .limits
        .get(resource)
        .or_else(|| resources.requests.get(resource))
        .map_or(Ok(0), |quantity| {
            quantity::count(quantity).ok_or_else(|| {
                unreadable(format!(
                    "pod `{}` asks for `{quantity}` of {resource}, which is not a whole number",
                    pod.metadata.name
                ))
            })
        })
}

fn unreadable(detail: impl std::fmt::Display) -> ComputeError {
    ComputeError::Unavailable(format!("the GPU nodes cannot be read: {detail}"))
}

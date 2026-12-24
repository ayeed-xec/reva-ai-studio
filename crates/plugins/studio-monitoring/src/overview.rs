use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use studio_ports::gpu::GpuDevice;
use studio_ports::metrics::{ClusterSnapshot, GpuUnit, NodeUsage, Reading};

use crate::occupant::{self, Occupant, ServedModels, Use};

pub(crate) const SERVING_NOT_COLLECTED: &str = "Serving metrics are not collected yet: the inference pods are not scraped by Prometheus, so latency and queue depth have no data.";
const NODES_NOT_MATCHED: &str = "Node memory readings do not name the GPU nodes the way the GPU readings do, so GPU node memory has no data.";

#[derive(Debug, Serialize, PartialEq)]
pub(crate) struct Overview {
    pub(crate) summary: Summary,
    pub(crate) devices: Vec<DeviceCard>,
    pub(crate) nodes: Vec<NodeCard>,
    pub(crate) serving_collected: bool,
    pub(crate) notes: Vec<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub(crate) struct Summary {
    pub(crate) gpu_memory_used_bytes: Option<f64>,
    pub(crate) gpu_memory_total_bytes: Option<f64>,
    pub(crate) gpu_node_memory_used_bytes: Option<f64>,
    pub(crate) gpu_node_memory_total_bytes: Option<f64>,
    pub(crate) devices_total: usize,
    pub(crate) devices_in_use: usize,
    pub(crate) cpu_busy_percent: Option<f64>,
}

#[derive(Debug, Serialize, PartialEq)]
pub(crate) struct DeviceCard {
    pub(crate) node: String,
    pub(crate) index: u32,
    pub(crate) mig_instance: Option<u32>,
    pub(crate) share: Option<String>,
    pub(crate) profile: Option<String>,
    pub(crate) product: Option<String>,
    pub(crate) memory_used_bytes: Option<f64>,
    pub(crate) memory_reserved_bytes: Option<f64>,
    pub(crate) memory_total_bytes: Option<f64>,
    pub(crate) activity_percent: Option<f64>,
    pub(crate) temperature_celsius: Option<f64>,
    pub(crate) power_watts: Option<f64>,
    #[serde(rename = "use")]
    pub(crate) kind: Use,
    pub(crate) use_label: String,
    pub(crate) pods: Vec<PodCard>,
}

#[derive(Debug, Serialize, PartialEq)]
pub(crate) struct PodCard {
    pub(crate) namespace: String,
    pub(crate) pod: String,
}

#[derive(Debug, Serialize, PartialEq)]
pub(crate) struct NodeCard {
    pub(crate) node: String,
    pub(crate) has_gpus: bool,
    pub(crate) memory_used_bytes: Option<f64>,
    pub(crate) memory_total_bytes: Option<f64>,
    pub(crate) cpu_busy_percent: Option<f64>,
    pub(crate) cpu_count: Option<f64>,
    pub(crate) top_pods: Vec<PodMemoryCard>,
}

#[derive(Debug, Serialize, PartialEq)]
pub(crate) struct PodMemoryCard {
    pub(crate) namespace: String,
    pub(crate) pod: String,
    pub(crate) memory_bytes: f64,
}

pub(crate) fn build(
    snapshot: ClusterSnapshot,
    configured: &[GpuDevice],
    shares: &BTreeMap<GpuDevice, String>,
    served: &ServedModels,
) -> Overview {
    let mut units: BTreeMap<GpuDevice, GpuUnit> = snapshot
        .gpus
        .into_iter()
        .map(|unit| (unit.device.clone(), unit))
        .collect();
    let live: Vec<GpuDevice> = units.keys().cloned().collect();
    for device in current(&live, configured) {
        units
            .entry(device.clone())
            .or_insert_with(|| silent(device));
    }
    let devices: Vec<DeviceCard> = units
        .into_values()
        .map(|unit| {
            let share = shares.get(&unit.device).cloned();
            DeviceCard {
                share,
                ..device_card(unit, served)
            }
        })
        .collect();
    let gpu_nodes: BTreeSet<String> = devices.iter().map(|card| card.node.clone()).collect();
    let nodes: Vec<NodeCard> = snapshot
        .nodes
        .into_iter()
        .map(|node| node_card(node, &gpu_nodes))
        .collect();
    let mut explanations = Vec::new();
    if !snapshot.serving_collected {
        explanations.push(SERVING_NOT_COLLECTED.to_owned());
    }
    let gpu_node_cards: Vec<&NodeCard> = nodes.iter().filter(|node| node.has_gpus).collect();
    if !gpu_nodes.is_empty() && !nodes.is_empty() && gpu_node_cards.is_empty() {
        explanations.push(NODES_NOT_MATCHED.to_owned());
    }
    let summary = Summary {
        gpu_memory_used_bytes: total(devices.iter().map(|card| card.memory_used_bytes)),
        gpu_memory_total_bytes: total(devices.iter().map(|card| card.memory_total_bytes)),
        gpu_node_memory_used_bytes: total(gpu_node_cards.iter().map(|node| node.memory_used_bytes)),
        gpu_node_memory_total_bytes: total(
            gpu_node_cards.iter().map(|node| node.memory_total_bytes),
        ),
        devices_total: devices.len(),
        devices_in_use: devices.iter().filter(|card| !card.pods.is_empty()).count(),
        cpu_busy_percent: cpu_busy(&nodes),
    };
    Overview {
        summary,
        devices,
        nodes,
        serving_collected: snapshot.serving_collected,
        notes: explanations,
    }
}

pub(crate) fn current(live: &[GpuDevice], configured: &[GpuDevice]) -> Vec<GpuDevice> {
    let on_gpu = |device: &GpuDevice| (device.node.clone(), device.index);
    let seen: BTreeSet<_> = live.iter().map(on_gpu).collect();
    let mut devices: Vec<GpuDevice> = configured
        .iter()
        .filter(|device| live.contains(device) || !seen.contains(&on_gpu(device)))
        .cloned()
        .collect();
    let extra: BTreeSet<GpuDevice> = live
        .iter()
        .filter(|device| !configured.contains(device))
        .cloned()
        .collect();
    devices.extend(extra);
    devices
}

fn silent(device: GpuDevice) -> GpuUnit {
    GpuUnit {
        device,
        product: None,
        profile: None,
        memory_used_bytes: Reading::NoData,
        memory_free_bytes: Reading::NoData,
        memory_reserved_bytes: Reading::NoData,
        activity_percent: Reading::NoData,
        temperature_celsius: Reading::NoData,
        power_watts: Reading::NoData,
        holders: Vec::new(),
    }
}

fn device_card(unit: GpuUnit, served: &ServedModels) -> DeviceCard {
    let Occupant { kind, label } =
        occupant::describe(&unit.holders, unit.memory_used_bytes, served);
    let used = value(unit.memory_used_bytes);
    let free = value(unit.memory_free_bytes);
    let reserved = value(unit.memory_reserved_bytes);
    let mut pods: Vec<PodCard> = Vec::new();
    for holder in unit.holders {
        if !pods
            .iter()
            .any(|seen| seen.namespace == holder.namespace && seen.pod == holder.pod)
        {
            pods.push(PodCard {
                namespace: holder.namespace,
                pod: holder.pod,
            });
        }
    }
    DeviceCard {
        node: unit.device.node.to_string(),
        index: unit.device.index,
        mig_instance: unit.device.mig_instance,
        share: None,
        profile: unit.profile,
        product: unit.product,
        memory_used_bytes: used.map(|used| used + reserved.unwrap_or(0.0)),
        memory_reserved_bytes: reserved,
        memory_total_bytes: match (used, free) {
            (Some(used), Some(free)) => Some(used + free + reserved.unwrap_or(0.0)),
            _ => None,
        },
        activity_percent: value(unit.activity_percent),
        temperature_celsius: value(unit.temperature_celsius),
        power_watts: value(unit.power_watts),
        kind,
        use_label: label,
        pods,
    }
}

fn node_card(node: NodeUsage, gpu_nodes: &BTreeSet<String>) -> NodeCard {
    let name = node.node.to_string();
    let installed = value(node.memory_total_bytes);
    let available = value(node.memory_available_bytes);
    NodeCard {
        has_gpus: gpu_nodes.contains(&name),
        node: name,
        memory_used_bytes: match (installed, available) {
            (Some(installed), Some(available)) => Some((installed - available).max(0.0)),
            _ => None,
        },
        memory_total_bytes: installed,
        cpu_busy_percent: value(node.cpu_busy_percent),
        cpu_count: value(node.cpu_count),
        top_pods: node
            .top_pods
            .into_iter()
            .map(|pod| PodMemoryCard {
                namespace: pod.pod.namespace,
                pod: pod.pod.pod,
                memory_bytes: pod.memory_bytes,
            })
            .collect(),
    }
}

fn cpu_busy(nodes: &[NodeCard]) -> Option<f64> {
    let measured: Vec<(f64, f64)> = nodes
        .iter()
        .filter_map(|node| Some((node.cpu_busy_percent?, node.cpu_count.unwrap_or(1.0))))
        .collect();
    let cores: f64 = measured.iter().map(|(_, cores)| cores).sum();
    (cores > 0.0).then(|| {
        measured
            .iter()
            .map(|(busy, cores)| busy * cores)
            .sum::<f64>()
            / cores
    })
}

fn total(values: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    values
        .flatten()
        .fold(None, |sum, value| Some(sum.unwrap_or(0.0) + value))
}

fn value(reading: Reading) -> Option<f64> {
    match reading {
        Reading::Value(value) => Some(value),
        Reading::NoData => None,
    }
}

#[cfg(test)]
mod tests {
    use studio_ports::gpu::NodeName;
    use studio_ports::inference::{ModelKind, Tier};
    use studio_ports::metrics::{PodMemory, PodName};
    use studio_ports::value::InvalidValue;

    use super::*;

    const GIB: f64 = 1_073_741_824.0;

    fn unit(device: GpuDevice, used: f64, free: f64, holders: Vec<PodName>) -> GpuUnit {
        GpuUnit {
            memory_used_bytes: Reading::Value(used * GIB),
            memory_free_bytes: Reading::Value(free * GIB),
            memory_reserved_bytes: Reading::Value(0.5 * GIB),
            activity_percent: Reading::Value(20.0),
            holders,
            ..silent(device)
        }
    }

    fn node(
        name: &str,
        installed: f64,
        available: f64,
        busy: f64,
        cores: f64,
    ) -> Result<NodeUsage, InvalidValue> {
        Ok(NodeUsage {
            node: NodeName::new(name)?,
            memory_total_bytes: Reading::Value(installed * GIB),
            memory_available_bytes: Reading::Value(available * GIB),
            cpu_busy_percent: Reading::Value(busy),
            cpu_count: Reading::Value(cores),
            top_pods: Vec::new(),
        })
    }

    fn chat_pod() -> PodName {
        PodName {
            namespace: "reva-inference".to_owned(),
            pod: "student-llm-5d9f7-x2k9q".to_owned(),
            container: Some("vllm".to_owned()),
        }
    }

    fn snapshot() -> Result<ClusterSnapshot, InvalidValue> {
        let worker_1 = NodeName::new("worker-1")?;
        let worker_2 = NodeName::new("worker-2")?;
        Ok(ClusterSnapshot {
            gpus: vec![
                unit(
                    GpuDevice::mig(worker_1.clone(), 0, 1),
                    43.0,
                    4.5,
                    vec![chat_pod()],
                ),
                unit(GpuDevice::mig(worker_1, 0, 2), 0.0, 47.5, Vec::new()),
                unit(GpuDevice::whole(worker_2, 0), 85.0, 10.5, Vec::new()),
            ],
            nodes: vec![
                node("cp-1", 32.0, 20.0, 10.0, 8.0)?,
                node("worker-1", 512.0, 400.0, 30.0, 128.0)?,
                NodeUsage {
                    top_pods: vec![PodMemory {
                        pod: chat_pod(),
                        memory_bytes: 18.0 * GIB,
                    }],
                    ..node("worker-2", 512.0, 300.0, 50.0, 128.0)?
                },
            ],
            serving_collected: false,
        })
    }

    #[test]
    fn the_summary_counts_reserved_memory_as_used() -> Result<(), InvalidValue> {
        let overview = build(snapshot()?, &[], &BTreeMap::new(), &ServedModels::default());

        assert_eq!(overview.summary.gpu_memory_used_bytes, Some(129.5 * GIB));
        assert_eq!(overview.summary.gpu_memory_total_bytes, Some(192.0 * GIB));
        Ok(())
    }

    #[test]
    fn host_memory_is_summed_over_the_gpu_nodes_only() -> Result<(), InvalidValue> {
        let overview = build(snapshot()?, &[], &BTreeMap::new(), &ServedModels::default());

        assert_eq!(
            overview.summary.gpu_node_memory_used_bytes,
            Some(324.0 * GIB)
        );
        assert_eq!(
            overview.summary.gpu_node_memory_total_bytes,
            Some(1024.0 * GIB)
        );
        let flagged: Vec<(&str, bool)> = overview
            .nodes
            .iter()
            .map(|node| (node.node.as_str(), node.has_gpus))
            .collect();
        assert_eq!(
            flagged,
            [("cp-1", false), ("worker-1", true), ("worker-2", true)]
        );
        Ok(())
    }

    #[test]
    fn cluster_cpu_is_weighted_by_core_count() -> Result<(), InvalidValue> {
        let overview = build(snapshot()?, &[], &BTreeMap::new(), &ServedModels::default());

        assert_eq!(
            overview.summary.cpu_busy_percent,
            Some((10.0 * 8.0 + 30.0 * 128.0 + 50.0 * 128.0) / 264.0)
        );
        Ok(())
    }

    #[test]
    fn a_held_unit_names_its_model_and_an_empty_one_is_free() -> Result<(), InvalidValue> {
        let mut served = ServedModels::default();
        served.add(Tier::Student, ModelKind::Chat, "Llama-3.2-1B".to_owned());

        let overview = build(snapshot()?, &[], &BTreeMap::new(), &served);

        let uses: Vec<(&str, Use)> = overview
            .devices
            .iter()
            .map(|card| (card.use_label.as_str(), card.kind))
            .collect();
        assert_eq!(
            uses,
            [
                ("Student chat model (Llama-3.2-1B)", Use::Serving),
                ("Free", Use::Free),
                ("In use, but no pod is named for it", Use::Unknown),
            ]
        );
        assert_eq!(overview.summary.devices_in_use, 1);
        assert_eq!(overview.summary.devices_total, 3);
        Ok(())
    }

    #[test]
    fn a_configured_slice_of_a_resliced_gpu_is_not_listed() -> Result<(), InvalidValue> {
        let stale = GpuDevice::mig(NodeName::new("worker-1")?, 0, 3);

        let overview = build(
            snapshot()?,
            &[stale],
            &BTreeMap::new(),
            &ServedModels::default(),
        );

        assert_eq!(overview.devices.len(), 3);
        assert_eq!(overview.summary.devices_total, 3);
        Ok(())
    }

    #[test]
    fn a_configured_unit_without_readings_is_listed_as_no_data() -> Result<(), InvalidValue> {
        let missing = GpuDevice::mig(NodeName::new("worker-1")?, 1, 2);

        let overview = build(
            snapshot()?,
            &[missing],
            &BTreeMap::new(),
            &ServedModels::default(),
        );

        let card = overview
            .devices
            .iter()
            .find(|card| card.index == 1)
            .ok_or_else(|| InvalidValue::new("device", "worker-1 GPU 1", "missing"))?;
        assert_eq!(card.memory_used_bytes, None);
        assert_eq!(card.memory_total_bytes, None);
        assert_eq!(card.activity_percent, None);
        assert_eq!(card.kind, Use::Unknown);
        Ok(())
    }

    #[test]
    fn a_unit_booked_as_a_share_carries_the_share_name() -> Result<(), InvalidValue> {
        let missing = GpuDevice::mig(NodeName::new("worker-1")?, 1, 2);
        let shares = BTreeMap::from([(missing.clone(), "R3".to_owned())]);

        let overview = build(snapshot()?, &[missing], &shares, &ServedModels::default());

        let named: Vec<(u32, Option<String>)> = overview
            .devices
            .iter()
            .map(|card| (card.index, card.share.clone()))
            .collect();
        assert!(named.contains(&(1, Some("R3".to_owned()))));
        assert_eq!(named.iter().filter(|(_, share)| share.is_some()).count(), 1);
        Ok(())
    }

    #[test]
    fn missing_serving_metrics_are_explained() -> Result<(), InvalidValue> {
        let overview = build(snapshot()?, &[], &BTreeMap::new(), &ServedModels::default());

        assert!(!overview.serving_collected);
        assert_eq!(overview.notes, [SERVING_NOT_COLLECTED]);
        Ok(())
    }

    #[test]
    fn an_empty_cluster_has_no_figures_rather_than_zeros() {
        let overview = build(
            ClusterSnapshot {
                serving_collected: true,
                ..ClusterSnapshot::default()
            },
            &[],
            &BTreeMap::new(),
            &ServedModels::default(),
        );

        assert_eq!(overview.summary.gpu_memory_used_bytes, None);
        assert_eq!(overview.summary.gpu_node_memory_used_bytes, None);
        assert_eq!(overview.summary.cpu_busy_percent, None);
        assert_eq!(overview.notes, Vec::<String>::new());
    }
}

use std::collections::{BTreeMap, BTreeSet};

use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::metrics::{
    ClusterSnapshot, GpuUnit, MetricsError, NodeUsage, PodMemory, PodName, Reading,
};

use super::api::{Labels, PrometheusApi, Sample};
use super::promql;

const PERCENT: f64 = 100.0;

struct GpuSamples {
    used: Vec<Sample>,
    free: Vec<Sample>,
    reserved: Vec<Sample>,
    engine_active: Vec<Sample>,
    utilisation: Vec<Sample>,
    temperature: Vec<Sample>,
    power: Vec<Sample>,
}

struct NodeSamples {
    memory_total: Vec<Sample>,
    memory_available: Vec<Sample>,
    cpu_busy: Vec<Sample>,
    cpu_count: Vec<Sample>,
    top_pods: Vec<Sample>,
}

#[derive(Default)]
struct UnitDraft {
    product: Option<String>,
    profile: Option<String>,
    used: Option<f64>,
    free: Option<f64>,
    reserved: Option<f64>,
    engine_active: Option<f64>,
    utilisation: Option<f64>,
    temperature: Option<f64>,
    power: Option<f64>,
    holders: BTreeSet<PodName>,
}

#[derive(Default)]
struct NodeDraft {
    memory_total: Option<f64>,
    memory_available: Option<f64>,
    cpu_busy: Option<f64>,
    cpu_count: Option<f64>,
    top_pods: Vec<PodMemory>,
}

type ParentReadings = (Option<f64>, Option<f64>, Option<String>);
type Slot<T> = fn(&mut T) -> &mut Option<f64>;

pub(super) async fn read(api: &PrometheusApi) -> Result<ClusterSnapshot, MetricsError> {
    let (used, free, reserved, engine_active, utilisation, temperature, power) = futures::try_join!(
        api.instant(promql::FB_USED),
        api.instant(promql::FB_FREE),
        api.instant(promql::FB_RESERVED),
        api.instant(promql::ENGINE_ACTIVE),
        api.instant(promql::GPU_UTIL),
        api.instant(promql::GPU_TEMP),
        api.instant(promql::GPU_POWER),
    )?;
    let queries = [
        promql::node_memory_total(),
        promql::node_memory_available(),
        promql::node_cpu_busy(),
        promql::node_cpu_count(),
        promql::top_pods_by_memory(),
    ];
    let [
        total_query,
        available_query,
        busy_query,
        count_query,
        pods_query,
    ] = &queries;
    let (memory_total, memory_available, cpu_busy, cpu_count, top_pods, serving) = futures::try_join!(
        api.instant(total_query),
        api.instant(available_query),
        api.instant(busy_query),
        api.instant(count_query),
        api.instant(pods_query),
        api.instant(promql::SERVING_COLLECTED),
    )?;
    Ok(ClusterSnapshot {
        gpus: gpu_units(GpuSamples {
            used,
            free,
            reserved,
            engine_active,
            utilisation,
            temperature,
            power,
        }),
        nodes: node_usage(NodeSamples {
            memory_total,
            memory_available,
            cpu_busy,
            cpu_count,
            top_pods,
        }),
        serving_collected: serving.iter().any(|sample| sample.value > 0.0),
    })
}

fn gpu_units(samples: GpuSamples) -> Vec<GpuUnit> {
    let mut drafts: BTreeMap<GpuDevice, UnitDraft> = BTreeMap::new();
    let fields: [(Vec<Sample>, Slot<UnitDraft>); 7] = [
        (samples.used, |draft| &mut draft.used),
        (samples.free, |draft| &mut draft.free),
        (samples.reserved, |draft| &mut draft.reserved),
        (samples.engine_active, |draft| &mut draft.engine_active),
        (samples.utilisation, |draft| &mut draft.utilisation),
        (samples.temperature, |draft| &mut draft.temperature),
        (samples.power, |draft| &mut draft.power),
    ];
    for (series, field) in fields {
        for sample in series {
            let Some(device) = promql::device(&sample.labels) else {
                continue;
            };
            let draft = drafts.entry(device).or_default();
            absorb_labels(draft, &sample.labels);
            let slot = field(draft);
            *slot = Some(slot.map_or(sample.value, |seen| seen.max(sample.value)));
        }
    }
    let partitioned: BTreeSet<(NodeName, u32)> = drafts
        .keys()
        .filter(|device| device.mig_instance.is_some())
        .map(|device| (device.node.clone(), device.index))
        .collect();
    let parents: BTreeMap<(NodeName, u32), ParentReadings> = drafts
        .iter()
        .filter(|(device, _)| device.mig_instance.is_none())
        .map(|(device, draft)| {
            (
                (device.node.clone(), device.index),
                (draft.temperature, draft.power, draft.product.clone()),
            )
        })
        .collect();
    drafts
        .into_iter()
        .filter(|(device, _)| {
            device.mig_instance.is_some()
                || !partitioned.contains(&(device.node.clone(), device.index))
        })
        .map(|(device, mut draft)| {
            if device.mig_instance.is_some()
                && let Some((temperature, power, product)) =
                    parents.get(&(device.node.clone(), device.index))
            {
                draft.temperature = draft.temperature.or(*temperature);
                draft.power = draft.power.or(*power);
                draft.product = draft.product.or_else(|| product.clone());
            }
            unit(device, draft)
        })
        .collect()
}

fn unit(device: GpuDevice, draft: UnitDraft) -> GpuUnit {
    let in_bytes =
        |value: Option<f64>| reading(value.map(|value| value * promql::BYTES_PER_MEBIBYTE));
    let activity = draft
        .engine_active
        .map(|share| share * PERCENT)
        .or(draft.utilisation.filter(|_| device.mig_instance.is_none()));
    GpuUnit {
        product: draft.product,
        profile: draft.profile,
        memory_used_bytes: in_bytes(draft.used),
        memory_free_bytes: in_bytes(draft.free),
        memory_reserved_bytes: in_bytes(draft.reserved),
        activity_percent: reading(activity),
        temperature_celsius: reading(draft.temperature),
        power_watts: reading(draft.power),
        holders: draft.holders.into_iter().collect(),
        device,
    }
}

fn absorb_labels(draft: &mut UnitDraft, labels: &Labels) {
    let text = |name: &str| labels.get(name).filter(|value| !value.is_empty()).cloned();
    if draft.product.is_none() {
        draft.product = text(promql::PRODUCT_LABEL);
    }
    if draft.profile.is_none() {
        draft.profile = text(promql::MIG_PROFILE_LABEL);
    }
    if let (Some(namespace), Some(pod)) = (text(promql::NAMESPACE_LABEL), text(promql::POD_LABEL)) {
        draft.holders.insert(PodName {
            namespace,
            pod,
            container: text(promql::CONTAINER_LABEL),
        });
    }
}

fn node_usage(samples: NodeSamples) -> Vec<NodeUsage> {
    let mut drafts: BTreeMap<NodeName, NodeDraft> = BTreeMap::new();
    let fields: [(Vec<Sample>, Slot<NodeDraft>); 4] = [
        (samples.memory_total, |draft| &mut draft.memory_total),
        (samples.memory_available, |draft| {
            &mut draft.memory_available
        }),
        (samples.cpu_busy, |draft| &mut draft.cpu_busy),
        (samples.cpu_count, |draft| &mut draft.cpu_count),
    ];
    for (series, field) in fields {
        for sample in series {
            if let Some(node) = node_named(&sample.labels, promql::HOST_LABEL) {
                *field(drafts.entry(node).or_default()) = Some(sample.value);
            }
        }
    }
    for sample in samples.top_pods {
        let (Some(node), Some(namespace), Some(pod)) = (
            node_named(&sample.labels, promql::KUBE_NODE_LABEL),
            sample.labels.get(promql::NAMESPACE_LABEL),
            sample.labels.get(promql::POD_LABEL),
        ) else {
            continue;
        };
        drafts.entry(node).or_default().top_pods.push(PodMemory {
            pod: PodName {
                namespace: namespace.clone(),
                pod: pod.clone(),
                container: None,
            },
            memory_bytes: sample.value,
        });
    }
    drafts
        .into_iter()
        .map(|(node, mut draft)| {
            draft
                .top_pods
                .sort_by(|left, right| right.memory_bytes.total_cmp(&left.memory_bytes));
            draft
                .top_pods
                .truncate(usize::from(promql::TOP_PODS_PER_NODE));
            NodeUsage {
                node,
                memory_total_bytes: reading(draft.memory_total),
                memory_available_bytes: reading(draft.memory_available),
                cpu_busy_percent: reading(draft.cpu_busy),
                cpu_count: reading(draft.cpu_count),
                top_pods: draft.top_pods,
            }
        })
        .collect()
}

fn node_named(labels: &Labels, label: &str) -> Option<NodeName> {
    NodeName::new(labels.get(label)?.as_str()).ok()
}

fn reading(value: Option<f64>) -> Reading {
    value.map_or(Reading::NoData, Reading::Value)
}

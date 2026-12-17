use std::collections::HashMap;
use std::time::Duration;

use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::inference::ModelId;
use studio_ports::metrics::{ClusterMetric, GpuMetric, ServingMetric};

pub(super) const NODE_LABEL: &str = "Hostname";
pub(super) const GPU_INDEX_LABEL: &str = "gpu";
pub(super) const MIG_INSTANCE_LABEL: &str = "GPU_I_ID";
pub(super) const MIG_PROFILE_LABEL: &str = "GPU_I_PROFILE";
pub(super) const PRODUCT_LABEL: &str = "modelName";
pub(super) const POD_LABEL: &str = "pod";
pub(super) const NAMESPACE_LABEL: &str = "namespace";
pub(super) const CONTAINER_LABEL: &str = "container";
pub(super) const HOST_LABEL: &str = "nodename";
pub(super) const KUBE_NODE_LABEL: &str = "node";
pub(super) const BYTES_PER_MEBIBYTE: f64 = 1_048_576.0;
pub(super) const FB_USED: &str = "DCGM_FI_DEV_FB_USED";
pub(super) const FB_FREE: &str = "DCGM_FI_DEV_FB_FREE";
pub(super) const FB_RESERVED: &str = "DCGM_FI_DEV_FB_RESERVED";
pub(super) const ENGINE_ACTIVE: &str = "DCGM_FI_PROF_GR_ENGINE_ACTIVE";
pub(super) const GPU_UTIL: &str = "DCGM_FI_DEV_GPU_UTIL";
pub(super) const GPU_TEMP: &str = "DCGM_FI_DEV_GPU_TEMP";
pub(super) const GPU_POWER: &str = "DCGM_FI_DEV_POWER_USAGE";
pub(super) const SERVING_COLLECTED: &str = r#"count({__name__=~"vllm:.+"})"#;
pub(super) const REQUESTS_RUNNING: &str = "vllm:num_requests_running";
pub(super) const REQUESTS_WAITING: &str = "vllm:num_requests_waiting";
pub(super) const TIME_TO_FIRST_TOKEN: &str = "vllm:time_to_first_token_seconds";
pub(super) const REQUEST_LATENCY: &str = "vllm:e2e_request_latency_seconds";
pub(super) const GENERATION_TOKENS: &str = "vllm:generation_tokens_total";
pub(super) const TOP_PODS_PER_NODE: u8 = 5;
const MODEL_LABEL: &str = "model_name";
const PERCENT: u8 = 100;
const CPU_WINDOW: &str = "5m";
const SERVING_WINDOW: &str = "5m";
const TYPICAL: &str = "0.5";
const SLOW: &str = "0.95";
const MEMORY_STEP: Duration = Duration::from_secs(300);
const SECONDS_PER_HOUR: u64 = 3600;
const HOST_NAMES: &str = "on (instance) group_left (nodename) node_uname_info";

pub(super) fn gpu_by_device(metric: GpuMetric) -> String {
    let whole = by_device(dcgm_series(metric));
    match metric {
        GpuMetric::Utilisation => format!(
            "{} or {whole}",
            by_device(&format!("{ENGINE_ACTIVE} * {PERCENT}"))
        ),
        GpuMetric::MemoryUsed | GpuMetric::Temperature | GpuMetric::Power => whole,
    }
}

pub(super) fn node_memory_total() -> String {
    per_host("node_memory_MemTotal_bytes")
}

pub(super) fn node_memory_available() -> String {
    per_host("node_memory_MemAvailable_bytes")
}

pub(super) fn node_cpu_busy() -> String {
    format!(
        "{PERCENT} * (1 - avg by ({HOST_LABEL}) (rate(node_cpu_seconds_total{{mode=\"idle\"}}[{CPU_WINDOW}]) * {HOST_NAMES}))"
    )
}

pub(super) fn node_cpu_count() -> String {
    format!("count by ({HOST_LABEL}) (node_cpu_seconds_total{{mode=\"idle\"}} * {HOST_NAMES})")
}

pub(super) fn top_pods_by_memory() -> String {
    format!(
        "topk by ({KUBE_NODE_LABEL}) ({TOP_PODS_PER_NODE}, sum by ({NAMESPACE_LABEL}, {POD_LABEL}) (container_memory_working_set_bytes{{container!=\"\", container!=\"POD\"}}) * on ({NAMESPACE_LABEL}, {POD_LABEL}) group_left ({KUBE_NODE_LABEL}) max by ({NAMESPACE_LABEL}, {POD_LABEL}, {KUBE_NODE_LABEL}) (kube_pod_info))"
    )
}

pub(super) fn gpu_memory_by_pod(window: Duration) -> String {
    format!(
        "sum by ({NAMESPACE_LABEL}, {POD_LABEL}) (sum_over_time({FB_USED}{{{POD_LABEL}!=\"\"}}[{}s:{}s])) * {} / {SECONDS_PER_HOUR}",
        window.as_secs(),
        MEMORY_STEP.as_secs(),
        MEMORY_STEP.as_secs()
    )
}

pub(super) fn cluster_total(metric: ClusterMetric) -> String {
    let reserved = format!("({} or {} * 0)", by_device(FB_RESERVED), by_device(FB_USED));
    match metric {
        ClusterMetric::GpuMemoryUsed => format!("sum({} + {reserved})", by_device(FB_USED)),
        ClusterMetric::GpuMemoryTotal => format!(
            "sum({} + {} + {reserved})",
            by_device(FB_USED),
            by_device(FB_FREE)
        ),
        ClusterMetric::GpuNodeMemoryUsed => format!(
            "sum((node_memory_MemTotal_bytes - node_memory_MemAvailable_bytes) * {HOST_NAMES} and on ({HOST_LABEL}) label_replace(group by ({NODE_LABEL}) ({FB_FREE}), \"{HOST_LABEL}\", \"$1\", \"{NODE_LABEL}\", \"(.+)\"))"
        ),
        ClusterMetric::CpuBusy => format!(
            "{PERCENT} * (1 - avg(rate(node_cpu_seconds_total{{mode=\"idle\"}}[{CPU_WINDOW}])))"
        ),
    }
}

pub(super) fn cluster_total_in_port_unit(metric: ClusterMetric, value: f64) -> f64 {
    match metric {
        ClusterMetric::GpuMemoryUsed | ClusterMetric::GpuMemoryTotal => value * BYTES_PER_MEBIBYTE,
        ClusterMetric::GpuNodeMemoryUsed | ClusterMetric::CpuBusy => value,
    }
}

fn per_host(series: &str) -> String {
    format!("max by ({HOST_LABEL}) ({series} * {HOST_NAMES})")
}

fn by_device(series: &str) -> String {
    format!("max by ({NODE_LABEL}, {GPU_INDEX_LABEL}, {MIG_INSTANCE_LABEL}) ({series})")
}

pub(super) fn serving(metric: ServingMetric, model: &ModelId) -> String {
    let selector = format!("{{{MODEL_LABEL}=\"{}\"}}", escaped(model.as_str()));
    let quantile = |quantile: &str, histogram: &str| {
        format!(
            "histogram_quantile({quantile}, sum by (le) (rate({histogram}_bucket{selector}[{SERVING_WINDOW}])))"
        )
    };
    match metric {
        ServingMetric::TimeToFirstTokenP50 => quantile(TYPICAL, TIME_TO_FIRST_TOKEN),
        ServingMetric::TimeToFirstTokenP95 => quantile(SLOW, TIME_TO_FIRST_TOKEN),
        ServingMetric::RequestLatencyP95 => quantile(SLOW, REQUEST_LATENCY),
        ServingMetric::RequestsRunning => format!("sum({REQUESTS_RUNNING}{selector})"),
        ServingMetric::RequestsWaiting => format!("sum({REQUESTS_WAITING}{selector})"),
        ServingMetric::GenerationTokensPerSecond => {
            format!("sum(rate({GENERATION_TOKENS}{selector}[{SERVING_WINDOW}]))")
        }
    }
}

pub(super) fn device(labels: &HashMap<String, String>) -> Option<GpuDevice> {
    let node = NodeName::new(labels.get(NODE_LABEL)?.as_str()).ok()?;
    let index = labels.get(GPU_INDEX_LABEL)?.parse().ok()?;
    match labels
        .get(MIG_INSTANCE_LABEL)
        .filter(|instance| !instance.is_empty())
    {
        None => Some(GpuDevice::whole(node, index)),
        Some(instance) => Some(GpuDevice::mig(node, index, instance.parse().ok()?)),
    }
}

pub(super) fn in_port_unit(metric: GpuMetric, value: f64) -> f64 {
    match metric {
        GpuMetric::MemoryUsed => value * BYTES_PER_MEBIBYTE,
        GpuMetric::Utilisation | GpuMetric::Temperature | GpuMetric::Power => value,
    }
}

fn dcgm_series(metric: GpuMetric) -> &'static str {
    match metric {
        GpuMetric::Utilisation => GPU_UTIL,
        GpuMetric::MemoryUsed => FB_USED,
        GpuMetric::Temperature => GPU_TEMP,
        GpuMetric::Power => GPU_POWER,
    }
}

fn escaped(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utilisation_prefers_engine_activity_because_the_old_counter_reads_zero_on_mig() {
        assert_eq!(
            gpu_by_device(GpuMetric::Utilisation),
            concat!(
                "max by (Hostname, gpu, GPU_I_ID) (DCGM_FI_PROF_GR_ENGINE_ACTIVE * 100) or ",
                "max by (Hostname, gpu, GPU_I_ID) (DCGM_FI_DEV_GPU_UTIL)"
            )
        );
    }

    #[test]
    fn gpu_memory_in_use_counts_reserved_memory_and_survives_a_missing_reserved_series() {
        assert_eq!(
            cluster_total(ClusterMetric::GpuMemoryUsed),
            concat!(
                "sum(max by (Hostname, gpu, GPU_I_ID) (DCGM_FI_DEV_FB_USED) + ",
                "(max by (Hostname, gpu, GPU_I_ID) (DCGM_FI_DEV_FB_RESERVED) or ",
                "max by (Hostname, gpu, GPU_I_ID) (DCGM_FI_DEV_FB_USED) * 0))"
            )
        );
    }

    #[test]
    fn gpu_memory_total_adds_used_free_and_reserved() {
        assert_eq!(
            cluster_total(ClusterMetric::GpuMemoryTotal),
            concat!(
                "sum(max by (Hostname, gpu, GPU_I_ID) (DCGM_FI_DEV_FB_USED) + ",
                "max by (Hostname, gpu, GPU_I_ID) (DCGM_FI_DEV_FB_FREE) + ",
                "(max by (Hostname, gpu, GPU_I_ID) (DCGM_FI_DEV_FB_RESERVED) or ",
                "max by (Hostname, gpu, GPU_I_ID) (DCGM_FI_DEV_FB_USED) * 0))"
            )
        );
    }

    #[test]
    fn gpu_node_memory_keeps_only_nodes_that_report_gpus() {
        assert_eq!(
            cluster_total(ClusterMetric::GpuNodeMemoryUsed),
            concat!(
                "sum((node_memory_MemTotal_bytes - node_memory_MemAvailable_bytes) ",
                "* on (instance) group_left (nodename) node_uname_info ",
                "and on (nodename) label_replace(group by (Hostname) (DCGM_FI_DEV_FB_FREE), ",
                r#""nodename", "$1", "Hostname", "(.+)"))"#
            )
        );
    }

    #[test]
    fn node_readings_are_keyed_by_host_name() {
        assert_eq!(
            node_memory_total(),
            "max by (nodename) (node_memory_MemTotal_bytes * on (instance) group_left (nodename) node_uname_info)"
        );
        assert_eq!(
            node_cpu_busy(),
            concat!(
                "100 * (1 - avg by (nodename) (rate(node_cpu_seconds_total{mode=\"idle\"}[5m]) ",
                "* on (instance) group_left (nodename) node_uname_info))"
            )
        );
    }

    #[test]
    fn top_pods_are_ranked_per_node_from_their_working_set() {
        assert_eq!(
            top_pods_by_memory(),
            concat!(
                "topk by (node) (5, sum by (namespace, pod) ",
                r#"(container_memory_working_set_bytes{container!="", container!="POD"}) "#,
                "* on (namespace, pod) group_left (node) max by (namespace, pod, node) (kube_pod_info))"
            )
        );
    }

    #[test]
    fn pod_gpu_memory_is_sampled_every_five_minutes_and_summed_into_mebibyte_hours() {
        assert_eq!(
            gpu_memory_by_pod(Duration::from_secs(864_000)),
            r#"sum by (namespace, pod) (sum_over_time(DCGM_FI_DEV_FB_USED{pod!=""}[864000s:300s])) * 300 / 3600"#
        );
    }

    #[test]
    fn an_empty_mig_instance_label_means_a_whole_gpu() -> Result<(), Box<dyn std::error::Error>> {
        let labels = HashMap::from([
            (NODE_LABEL.to_owned(), "worker-2".to_owned()),
            (GPU_INDEX_LABEL.to_owned(), "1".to_owned()),
            (MIG_INSTANCE_LABEL.to_owned(), String::new()),
        ]);

        assert_eq!(
            device(&labels),
            Some(GpuDevice::whole(NodeName::new("worker-2")?, 1))
        );
        Ok(())
    }

    #[test]
    fn each_serving_reading_asks_for_the_standard_vllm_series()
    -> Result<(), Box<dyn std::error::Error>> {
        let model = ModelId::new("student-chat")?;
        let asked = |metric| serving(metric, &model);

        assert_eq!(
            asked(ServingMetric::RequestsRunning),
            r#"sum(vllm:num_requests_running{model_name="student-chat"})"#
        );
        assert_eq!(
            asked(ServingMetric::RequestsWaiting),
            r#"sum(vllm:num_requests_waiting{model_name="student-chat"})"#
        );
        assert_eq!(
            asked(ServingMetric::TimeToFirstTokenP50),
            r#"histogram_quantile(0.5, sum by (le) (rate(vllm:time_to_first_token_seconds_bucket{model_name="student-chat"}[5m])))"#
        );
        assert_eq!(
            asked(ServingMetric::TimeToFirstTokenP95),
            r#"histogram_quantile(0.95, sum by (le) (rate(vllm:time_to_first_token_seconds_bucket{model_name="student-chat"}[5m])))"#
        );
        assert_eq!(
            asked(ServingMetric::RequestLatencyP95),
            r#"histogram_quantile(0.95, sum by (le) (rate(vllm:e2e_request_latency_seconds_bucket{model_name="student-chat"}[5m])))"#
        );
        assert_eq!(
            asked(ServingMetric::GenerationTokensPerSecond),
            r#"sum(rate(vllm:generation_tokens_total{model_name="student-chat"}[5m]))"#
        );
        Ok(())
    }

    #[test]
    fn model_name_cannot_close_its_label_matcher() -> Result<(), Box<dyn std::error::Error>> {
        let model = ModelId::new(r#"chat"}or(vector(1))"#)?;

        let query = serving(ServingMetric::RequestsWaiting, &model);

        assert_eq!(
            query,
            r#"sum(vllm:num_requests_waiting{model_name="chat\"}or(vector(1))"})"#
        );
        Ok(())
    }
}

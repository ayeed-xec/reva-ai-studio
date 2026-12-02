use std::collections::HashMap;

use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::inference::ModelId;
use studio_ports::metrics::{GpuMetric, ServingMetric};

const NODE_LABEL: &str = "Hostname";
const GPU_INDEX_LABEL: &str = "gpu";
const MIG_INSTANCE_LABEL: &str = "GPU_I_ID";
const MODEL_LABEL: &str = "model_name";
const BYTES_PER_MEBIBYTE: f64 = 1_048_576.0;
const MIG_ENGINE_ACTIVE: &str = "DCGM_FI_PROF_GR_ENGINE_ACTIVE";
const PERCENT: u8 = 100;

pub(super) fn gpu_by_device(metric: GpuMetric) -> String {
    let whole = by_device(dcgm_series(metric));
    match metric {
        GpuMetric::Utilisation => format!(
            "{whole} or {}",
            by_device(&format!(
                "{MIG_ENGINE_ACTIVE}{{{MIG_INSTANCE_LABEL}!=\"\"}} * {PERCENT}"
            ))
        ),
        GpuMetric::MemoryUsed | GpuMetric::Temperature | GpuMetric::Power => whole,
    }
}

fn by_device(series: &str) -> String {
    format!("max by ({NODE_LABEL}, {GPU_INDEX_LABEL}, {MIG_INSTANCE_LABEL}) ({series})")
}

pub(super) fn serving(metric: ServingMetric, model: &ModelId) -> String {
    let selector = format!("{{{MODEL_LABEL}=\"{}\"}}", escaped(model.as_str()));
    match metric {
        ServingMetric::TimeToFirstTokenP95 => format!(
            "histogram_quantile(0.95, sum by (le) (rate(vllm:time_to_first_token_seconds_bucket{selector}[5m])))"
        ),
        ServingMetric::RequestsRunning => format!("sum(vllm:num_requests_running{selector})"),
        ServingMetric::RequestsWaiting => format!("sum(vllm:num_requests_waiting{selector})"),
    }
}

pub(super) fn device(labels: &HashMap<String, String>) -> Option<GpuDevice> {
    let node = NodeName::new(labels.get(NODE_LABEL)?.as_str()).ok()?;
    let index = labels.get(GPU_INDEX_LABEL)?.parse().ok()?;
    match labels.get(MIG_INSTANCE_LABEL) {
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
        GpuMetric::Utilisation => "DCGM_FI_DEV_GPU_UTIL",
        GpuMetric::MemoryUsed => "DCGM_FI_DEV_FB_USED",
        GpuMetric::Temperature => "DCGM_FI_DEV_GPU_TEMP",
        GpuMetric::Power => "DCGM_FI_DEV_POWER_USAGE",
    }
}

fn escaped(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utilisation_reads_whole_gpus_and_mig_instances_from_their_own_series() {
        assert_eq!(
            gpu_by_device(GpuMetric::Utilisation),
            concat!(
                "max by (Hostname, gpu, GPU_I_ID) (DCGM_FI_DEV_GPU_UTIL) or ",
                r#"max by (Hostname, gpu, GPU_I_ID) (DCGM_FI_PROF_GR_ENGINE_ACTIVE{GPU_I_ID!=""} * 100)"#
            )
        );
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

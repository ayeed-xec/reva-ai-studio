use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::Serialize;
use studio_plugin::{PluginState, Problem};
use studio_ports::gpu::GpuDevice;
use studio_ports::metrics::{GpuMetric, GpuReading, MetricsError, MetricsSource, Reading};
use time::OffsetDateTime;

pub(crate) struct Fleet {
    pub(crate) metrics: Arc<dyn MetricsSource>,
    pub(crate) devices: Vec<GpuDevice>,
}

#[derive(Serialize)]
pub(crate) struct GpuBoard {
    #[serde(with = "time::serde::rfc3339")]
    read_at: OffsetDateTime,
    gpus: Vec<GpuCard>,
}

#[derive(Serialize)]
struct GpuCard {
    node: String,
    index: u32,
    mig_instance: Option<u32>,
    memory_used_bytes: Option<f64>,
    utilisation_percent: Option<f64>,
    temperature_celsius: Option<f64>,
    power_watts: Option<f64>,
}

pub(crate) async fn gpus(
    State(state): State<PluginState>,
    Extension(fleet): Extension<Arc<Fleet>>,
) -> Result<Json<GpuBoard>, Problem> {
    let read = |metric| fleet.metrics.gpu_now(metric, &fleet.devices);
    let (memory, utilisation, temperature, power) = futures::try_join!(
        read(GpuMetric::MemoryUsed),
        read(GpuMetric::Utilisation),
        read(GpuMetric::Temperature),
        read(GpuMetric::Power),
    )
    .map_err(|error| unavailable(&error))?;
    let gpus = fleet
        .devices
        .iter()
        .zip(memory)
        .zip(utilisation)
        .zip(temperature)
        .zip(power)
        .map(
            |((((device, memory), utilisation), temperature), power)| GpuCard {
                node: device.node.as_str().to_owned(),
                index: device.index,
                mig_instance: device.mig_instance,
                memory_used_bytes: value(&memory),
                utilisation_percent: value(&utilisation),
                temperature_celsius: value(&temperature),
                power_watts: value(&power),
            },
        )
        .collect();
    Ok(Json(GpuBoard {
        read_at: state.clock.now(),
        gpus,
    }))
}

fn value(reading: &GpuReading) -> Option<f64> {
    match reading.reading {
        Reading::Value(value) => Some(value),
        Reading::NoData => None,
    }
}

fn unavailable(error: &MetricsError) -> Problem {
    let (status, code) = match error {
        MetricsError::Unavailable(_) => (StatusCode::SERVICE_UNAVAILABLE, "metrics_unavailable"),
        MetricsError::Rejected(_) => (StatusCode::BAD_GATEWAY, "metrics_refused"),
    };
    Problem::new(status, code, error.to_string())
}

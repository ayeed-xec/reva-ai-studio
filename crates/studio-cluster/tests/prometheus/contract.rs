use std::time::Duration;

use studio_ports::contract::metrics::{self, MetricsFixture};
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::inference::ModelId;
use studio_ports::metrics::{GpuMetric, RangeQuery};

use crate::fake::{FakePrometheus, Fixture, TestResult, fixture_time};

#[tokio::test]
async fn prometheus_source_meets_the_metrics_contract() -> TestResult {
    let prometheus = FakePrometheus::start(vec![
        Fixture::instant(
            "DCGM_FI_DEV_GPU_TEMP",
            include_str!("fixtures/gpu_temperature_now.json"),
        ),
        Fixture::range(
            "DCGM_FI_DEV_GPU_TEMP",
            include_str!("fixtures/gpu_temperature_range.json"),
        ),
        Fixture::instant(
            "vllm:num_requests_waiting",
            include_str!("fixtures/requests_waiting_now.json"),
        ),
    ])
    .await?;
    let node = NodeName::new("worker-2")?;
    let fixture = MetricsFixture {
        metric: GpuMetric::Temperature,
        present: GpuDevice::whole(node.clone(), 0),
        absent: GpuDevice::whole(node, 7),
        window: RangeQuery::new(
            fixture_time(60)?,
            fixture_time(540)?,
            Duration::from_secs(60),
        )?,
        model: ModelId::new("student-chat")?,
    };

    metrics::run(&prometheus.source()?, &fixture).await?;
    Ok(())
}

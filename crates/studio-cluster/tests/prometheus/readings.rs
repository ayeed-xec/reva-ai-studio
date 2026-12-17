use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::inference::ModelId;
use studio_ports::metrics::{GpuMetric, GpuReading, MetricsSource, Reading, ServingMetric};

use crate::fake::{FakePrometheus, Fixture, MEBIBYTE, TestResult};

#[tokio::test]
async fn returns_all_four_gpus_keyed_by_node_and_index() -> TestResult {
    let prometheus = FakePrometheus::start(vec![Fixture::instant(
        "DCGM_FI_DEV_GPU_UTIL",
        include_str!("fixtures/gpu_utilisation_now.json"),
    )])
    .await?;
    let worker_1 = NodeName::new("worker-1")?;
    let worker_2 = NodeName::new("worker-2")?;
    let devices = [
        GpuDevice::whole(worker_1.clone(), 0),
        GpuDevice::whole(worker_1, 1),
        GpuDevice::whole(worker_2.clone(), 0),
        GpuDevice::whole(worker_2, 1),
    ];

    let readings = prometheus
        .source()?
        .gpu_now(GpuMetric::Utilisation, &devices)
        .await?;

    let expected: Vec<GpuReading> = devices
        .into_iter()
        .zip([87.0, 0.0, 42.5, 12.0])
        .map(|(device, value)| GpuReading {
            device,
            reading: Reading::Value(value),
        })
        .collect();
    assert_eq!(readings, expected);
    Ok(())
}

#[tokio::test]
async fn idle_gpu_reads_zero_and_missing_gpu_reads_no_data() -> TestResult {
    let prometheus = FakePrometheus::start(vec![Fixture::instant(
        "DCGM_FI_DEV_GPU_UTIL",
        include_str!("fixtures/gpu_utilisation_now.json"),
    )])
    .await?;
    let idle = GpuDevice::whole(NodeName::new("worker-1")?, 1);
    let missing = GpuDevice::whole(NodeName::new("worker-2")?, 7);

    let readings = prometheus
        .source()?
        .gpu_now(GpuMetric::Utilisation, &[idle, missing])
        .await?;

    let values: Vec<Reading> = readings.iter().map(|reading| reading.reading).collect();
    assert_eq!(values, [Reading::Value(0.0), Reading::NoData]);
    Ok(())
}

#[tokio::test]
async fn memory_is_read_in_bytes_per_mig_instance() -> TestResult {
    let prometheus = FakePrometheus::start(vec![Fixture::instant(
        "DCGM_FI_DEV_FB_USED",
        include_str!("fixtures/gpu_memory_now.json"),
    )])
    .await?;
    let worker_1 = NodeName::new("worker-1")?;
    let devices = [
        GpuDevice::mig(worker_1.clone(), 1, 1),
        GpuDevice::mig(worker_1.clone(), 1, 2),
        GpuDevice::whole(worker_1.clone(), 1),
        GpuDevice::whole(worker_1, 0),
    ];

    let readings = prometheus
        .source()?
        .gpu_now(GpuMetric::MemoryUsed, &devices)
        .await?;

    let values: Vec<Reading> = readings.iter().map(|reading| reading.reading).collect();
    assert_eq!(
        values,
        [
            Reading::Value(2048.0 * MEBIBYTE),
            Reading::Value(30720.0 * MEBIBYTE),
            Reading::NoData,
            Reading::Value(40960.0 * MEBIBYTE),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn model_latency_is_read_when_its_series_exists() -> TestResult {
    let prometheus = FakePrometheus::start(vec![Fixture::instant(
        "vllm:time_to_first_token_seconds_bucket",
        include_str!("fixtures/time_to_first_token_now.json"),
    )])
    .await?;

    let reading = prometheus
        .source()?
        .serving_now(
            ServingMetric::TimeToFirstTokenP95,
            &ModelId::new("student-chat")?,
        )
        .await?;

    assert_eq!(reading, Reading::Value(0.184));
    Ok(())
}

#[tokio::test]
async fn model_metrics_without_series_read_no_data() -> TestResult {
    let prometheus = FakePrometheus::start(Vec::new()).await?;
    let source = prometheus.source()?;
    let model = ModelId::new("student-chat")?;

    for metric in [
        ServingMetric::TimeToFirstTokenP50,
        ServingMetric::TimeToFirstTokenP95,
        ServingMetric::RequestLatencyP95,
        ServingMetric::RequestsRunning,
        ServingMetric::RequestsWaiting,
        ServingMetric::GenerationTokensPerSecond,
    ] {
        assert_eq!(
            source.serving_now(metric, &model).await?,
            Reading::NoData,
            "{metric:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn latency_without_recent_requests_reads_no_data() -> TestResult {
    let prometheus = FakePrometheus::start(vec![Fixture::instant(
        "vllm:time_to_first_token_seconds_bucket",
        include_str!("fixtures/time_to_first_token_idle.json"),
    )])
    .await?;

    let reading = prometheus
        .source()?
        .serving_now(
            ServingMetric::TimeToFirstTokenP95,
            &ModelId::new("student-chat")?,
        )
        .await?;

    assert_eq!(reading, Reading::NoData);
    Ok(())
}

#[tokio::test]
async fn utilisation_covers_whole_gpus_and_each_mig_instance() -> TestResult {
    let prometheus = FakePrometheus::start(vec![Fixture::instant(
        "DCGM_FI_PROF_GR_ENGINE_ACTIVE",
        include_str!("fixtures/gpu_utilisation_mig_now.json"),
    )])
    .await?;
    let worker_1 = NodeName::new("worker-1")?;
    let worker_2 = NodeName::new("worker-2")?;
    let devices = [
        GpuDevice::whole(worker_2.clone(), 0),
        GpuDevice::whole(worker_2, 1),
        GpuDevice::mig(worker_1.clone(), 0, 1),
        GpuDevice::mig(worker_1.clone(), 0, 2),
        GpuDevice::mig(worker_1.clone(), 1, 1),
        GpuDevice::mig(worker_1, 1, 2),
    ];

    let readings = prometheus
        .source()?
        .gpu_now(GpuMetric::Utilisation, &devices)
        .await?;

    let values: Vec<Reading> = readings.iter().map(|reading| reading.reading).collect();
    assert_eq!(
        values,
        [
            Reading::Value(64.0),
            Reading::Value(0.0),
            Reading::Value(25.0),
            Reading::Value(0.0),
            Reading::Value(92.5),
            Reading::NoData,
        ]
    );
    Ok(())
}

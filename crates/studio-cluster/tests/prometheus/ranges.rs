use std::time::Duration;

use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::metrics::{ClusterMetric, GpuMetric, MetricsSource, Point, RangeQuery};

use crate::fake::{FakePrometheus, Fixture, MEBIBYTE, TestResult, fixture_time};

const MINUTE: Duration = Duration::from_secs(60);

async fn temperatures() -> TestResult<FakePrometheus> {
    FakePrometheus::start(vec![Fixture::range(
        "DCGM_FI_DEV_GPU_TEMP",
        include_str!("fixtures/gpu_temperature_range.json"),
    )])
    .await
}

fn points(samples: &[(i64, f64)]) -> TestResult<Vec<Point>> {
    samples
        .iter()
        .map(|&(seconds, value)| {
            Ok(Point {
                at: fixture_time(seconds)?,
                value,
            })
        })
        .collect()
}

#[tokio::test]
async fn range_holds_the_devices_samples_inside_the_window_oldest_first() -> TestResult {
    let prometheus = temperatures().await?;
    let window = RangeQuery::new(fixture_time(120)?, fixture_time(300)?, MINUTE)?;
    let device = GpuDevice::whole(NodeName::new("worker-2")?, 0);

    let samples = prometheus
        .source()?
        .gpu_range(GpuMetric::Temperature, &device, &window)
        .await?;

    assert_eq!(
        samples,
        points(&[(120, 54.0), (180, 57.0), (240, 61.0), (300, 63.0)])?
    );
    Ok(())
}

#[tokio::test]
async fn samples_that_are_not_numbers_are_left_out_of_a_range() -> TestResult {
    let prometheus = temperatures().await?;
    let window = RangeQuery::new(fixture_time(120)?, fixture_time(240)?, MINUTE)?;
    let device = GpuDevice::whole(NodeName::new("worker-2")?, 1);

    let samples = prometheus
        .source()?
        .gpu_range(GpuMetric::Temperature, &device, &window)
        .await?;

    assert_eq!(samples, points(&[(120, 39.0), (240, 40.0)])?);
    Ok(())
}

#[tokio::test]
async fn range_of_a_device_without_series_is_empty() -> TestResult {
    let prometheus = temperatures().await?;
    let window = RangeQuery::new(fixture_time(0)?, fixture_time(600)?, MINUTE)?;
    let device = GpuDevice::whole(NodeName::new("worker-1")?, 0);

    let samples = prometheus
        .source()?
        .gpu_range(GpuMetric::Temperature, &device, &window)
        .await?;

    assert_eq!(samples, []);
    Ok(())
}

#[tokio::test]
async fn memory_range_of_a_mig_instance_is_in_bytes() -> TestResult {
    let prometheus = FakePrometheus::start(vec![Fixture::range(
        "DCGM_FI_DEV_FB_USED",
        include_str!("fixtures/gpu_memory_range.json"),
    )])
    .await?;
    let window = RangeQuery::new(fixture_time(0)?, fixture_time(120)?, MINUTE)?;
    let device = GpuDevice::mig(NodeName::new("worker-1")?, 1, 2);

    let samples = prometheus
        .source()?
        .gpu_range(GpuMetric::MemoryUsed, &device, &window)
        .await?;

    assert_eq!(
        samples,
        points(&[
            (0, 30720.0 * MEBIBYTE),
            (60, 30784.0 * MEBIBYTE),
            (120, 31744.0 * MEBIBYTE),
        ])?
    );
    Ok(())
}

#[tokio::test]
async fn cluster_gpu_memory_history_is_in_bytes() -> TestResult {
    let prometheus = FakePrometheus::start(vec![Fixture::range(
        "DCGM_FI_DEV_FB_RESERVED",
        include_str!("fixtures/cluster_gpu_memory_range.json"),
    )])
    .await?;
    let window = RangeQuery::new(fixture_time(0)?, fixture_time(120)?, MINUTE)?;

    let samples = prometheus
        .source()?
        .cluster_range(ClusterMetric::GpuMemoryUsed, &window)
        .await?;

    assert_eq!(
        samples,
        points(&[
            (0, 180_000.0 * MEBIBYTE),
            (60, 182_000.0 * MEBIBYTE),
            (120, 184_400.0 * MEBIBYTE),
        ])?
    );
    Ok(())
}

#[tokio::test]
async fn cluster_history_without_series_is_empty() -> TestResult {
    let prometheus = FakePrometheus::start(Vec::new()).await?;
    let window = RangeQuery::new(fixture_time(0)?, fixture_time(120)?, MINUTE)?;

    let samples = prometheus
        .source()?
        .cluster_range(ClusterMetric::CpuBusy, &window)
        .await?;

    assert_eq!(samples, Vec::<Point>::new());
    Ok(())
}

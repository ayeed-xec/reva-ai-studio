//! The contract of [`MetricsSource`].

use super::{Checked, ContractViolation, ensure};
use crate::gpu::GpuDevice;
use crate::inference::ModelId;
use crate::metrics::{GpuMetric, MetricsSource, RangeQuery, Reading, ServingMetric};

/// The series the metrics suite reads.
///
/// ```
/// use std::time::Duration;
/// use studio_ports::contract::metrics::MetricsFixture;
/// use studio_ports::gpu::{GpuDevice, NodeName};
/// use studio_ports::inference::ModelId;
/// use studio_ports::metrics::{GpuMetric, RangeQuery};
/// use time::OffsetDateTime;
///
/// let node = NodeName::new("worker-2")?;
/// let start = OffsetDateTime::UNIX_EPOCH;
/// let fixture = MetricsFixture {
///     metric: GpuMetric::Utilisation,
///     present: GpuDevice::whole(node.clone(), 0),
///     absent: GpuDevice::whole(node, 7),
///     window: RangeQuery::new(start, start + Duration::from_secs(600), Duration::from_secs(60))?,
///     model: ModelId::new("student-chat")?,
/// };
/// # drop(fixture);
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone)]
pub struct MetricsFixture {
    /// The GPU metric the suite reads.
    pub metric: GpuMetric,
    /// A device with samples of `metric` inside `window`.
    pub present: GpuDevice,
    /// A device with no series at all.
    pub absent: GpuDevice,
    /// The window the suite reads ranges over.
    pub window: RangeQuery,
    /// A model whose serving metrics the suite reads.
    pub model: ModelId,
}

/// Runs every metrics check against `source`.
///
/// ```
/// use std::time::Duration;
/// use studio_ports::contract::metrics::{run, MetricsFixture};
/// use studio_ports::fakes::RecordedMetrics;
/// use studio_ports::gpu::{GpuDevice, NodeName};
/// use studio_ports::inference::ModelId;
/// use studio_ports::metrics::{GpuMetric, Point, RangeQuery};
/// use time::OffsetDateTime;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let node = NodeName::new("worker-2")?;
/// let start = OffsetDateTime::UNIX_EPOCH;
/// let fixture = MetricsFixture {
///     metric: GpuMetric::Power,
///     present: GpuDevice::whole(node.clone(), 0),
///     absent: GpuDevice::whole(node, 7),
///     window: RangeQuery::new(start, start + Duration::from_secs(600), Duration::from_secs(60))?,
///     model: ModelId::new("student-chat")?,
/// };
/// let metrics = RecordedMetrics::new();
/// metrics.record_gpu(&fixture.present, fixture.metric, [Point { at: start, value: 310.0 }]);
/// run(&metrics, &fixture).await?;
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns the first check the source fails.
pub async fn run(
    source: &dyn MetricsSource,
    fixture: &MetricsFixture,
) -> Result<(), ContractViolation> {
    readings_follow_requested_devices(source, fixture).await?;
    range_lies_inside_window_in_order(source, fixture).await?;
    missing_range_is_empty(source, fixture).await?;
    serving_metric_is_readable(source, fixture).await
}

async fn readings_follow_requested_devices(
    source: &dyn MetricsSource,
    fixture: &MetricsFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "readings_follow_requested_devices";
    let devices = [fixture.present.clone(), fixture.absent.clone()];
    let readings = source
        .gpu_now(fixture.metric, &devices)
        .await
        .during(CHECK)?;
    let order: Vec<&GpuDevice> = readings.iter().map(|reading| &reading.device).collect();
    ensure(order == devices.iter().collect::<Vec<_>>(), CHECK, || {
        format!("asked for {devices:?}, got readings for {order:?}")
    })?;
    let present = readings.first().map(|reading| reading.reading);
    let absent = readings.get(1).map(|reading| reading.reading);
    ensure(matches!(present, Some(Reading::Value(_))), CHECK, || {
        format!("the present device read as {present:?}")
    })?;
    ensure(absent == Some(Reading::NoData), CHECK, || {
        format!("a device with no series read as {absent:?}, not NoData")
    })
}

async fn range_lies_inside_window_in_order(
    source: &dyn MetricsSource,
    fixture: &MetricsFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "range_lies_inside_window_in_order";
    let points = source
        .gpu_range(fixture.metric, &fixture.present, &fixture.window)
        .await
        .during(CHECK)?;
    ensure(!points.is_empty(), CHECK, || {
        "the present device has no samples in the window".to_owned()
    })?;
    ensure(
        points.iter().all(|point| fixture.window.contains(point.at)),
        CHECK,
        || "a sample lies outside the window".to_owned(),
    )?;
    ensure(
        points.windows(2).all(|pair| match pair {
            [earlier, later] => earlier.at <= later.at,
            _ => true,
        }),
        CHECK,
        || "samples are not oldest first".to_owned(),
    )
}

async fn missing_range_is_empty(
    source: &dyn MetricsSource,
    fixture: &MetricsFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "missing_range_is_empty";
    let points = source
        .gpu_range(fixture.metric, &fixture.absent, &fixture.window)
        .await
        .during(CHECK)?;
    ensure(points.is_empty(), CHECK, || {
        format!("a device with no series returned {} samples", points.len())
    })
}

async fn serving_metric_is_readable(
    source: &dyn MetricsSource,
    fixture: &MetricsFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "serving_metric_is_readable";
    source
        .serving_now(ServingMetric::RequestsWaiting, &fixture.model)
        .await
        .during(CHECK)
        .map(|_| ())
}

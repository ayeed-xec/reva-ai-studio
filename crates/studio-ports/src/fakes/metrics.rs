use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;

use super::{Faults, lock};
use crate::gpu::GpuDevice;
use crate::inference::ModelId;
use crate::metrics::{
    ClusterMetric, ClusterSnapshot, GpuMetric, GpuReading, MetricsError, MetricsSource,
    PodGpuMemory, Point, RangeQuery, Reading, ServingMetric,
};

/// A metrics source that answers from series recorded by the test.
///
/// A device or model with nothing recorded has no series, so it reads as
/// [`Reading::NoData`].
///
/// ```
/// use studio_ports::fakes::RecordedMetrics;
/// use studio_ports::gpu::{GpuDevice, NodeName};
/// use studio_ports::metrics::{GpuMetric, Point};
/// use time::OffsetDateTime;
///
/// let metrics = RecordedMetrics::new();
/// let device = GpuDevice::mig(NodeName::new("worker-1")?, 0, 1);
/// metrics.record_gpu(&device, GpuMetric::Utilisation, [Point { at: OffsetDateTime::UNIX_EPOCH, value: 3.0 }]);
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
pub struct RecordedMetrics {
    series: Mutex<Series>,
    faults: Faults<MetricsError>,
}

#[derive(Default)]
struct Series {
    gpu: HashMap<(GpuDevice, GpuMetric), Vec<Point>>,
    serving: HashMap<(ModelId, ServingMetric), f64>,
    cluster: ClusterSnapshot,
    totals: HashMap<ClusterMetric, Vec<Point>>,
    pods: Vec<PodGpuMemory>,
}

impl RecordedMetrics {
    /// A source with no series.
    #[must_use]
    pub fn new() -> Self {
        Self {
            series: Mutex::new(Series::default()),
            faults: Faults::new(),
        }
    }

    /// Adds `points` to the series of `metric` for `device`.
    pub fn record_gpu(
        &self,
        device: &GpuDevice,
        metric: GpuMetric,
        points: impl IntoIterator<Item = Point>,
    ) {
        let mut series = lock(&self.series);
        let recorded = series.gpu.entry((device.clone(), metric)).or_default();
        recorded.extend(points);
        recorded.sort_by_key(|point| point.at);
    }

    /// Sets the current value of `metric` for `model`.
    pub fn record_serving(&self, model: &ModelId, metric: ServingMetric, value: f64) {
        lock(&self.series)
            .serving
            .insert((model.clone(), metric), value);
    }

    /// Sets what [`MetricsSource::cluster_now`] answers.
    pub fn record_cluster(&self, snapshot: ClusterSnapshot) {
        lock(&self.series).cluster = snapshot;
    }

    /// Adds `points` to the history of a cluster-wide total.
    pub fn record_cluster_total(
        &self,
        metric: ClusterMetric,
        points: impl IntoIterator<Item = Point>,
    ) {
        let mut series = lock(&self.series);
        let recorded = series.totals.entry(metric).or_default();
        recorded.extend(points);
        recorded.sort_by_key(|point| point.at);
    }

    /// Sets what [`MetricsSource::gpu_memory_by_pod`] answers.
    pub fn record_pod_gpu_memory(&self, pods: impl IntoIterator<Item = PodGpuMemory>) {
        lock(&self.series).pods = pods.into_iter().collect();
    }

    /// The latency and failures applied to each call.
    #[must_use]
    pub fn faults(&self) -> &Faults<MetricsError> {
        &self.faults
    }
}

impl Default for RecordedMetrics {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl MetricsSource for RecordedMetrics {
    async fn gpu_now(
        &self,
        metric: GpuMetric,
        devices: &[GpuDevice],
    ) -> Result<Vec<GpuReading>, MetricsError> {
        self.faults.admit().await?;
        let series = lock(&self.series);
        Ok(devices
            .iter()
            .map(|device| GpuReading {
                device: device.clone(),
                reading: series
                    .gpu
                    .get(&(device.clone(), metric))
                    .and_then(|points| points.last())
                    .map_or(Reading::NoData, |point| Reading::Value(point.value)),
            })
            .collect())
    }

    async fn gpu_range(
        &self,
        metric: GpuMetric,
        device: &GpuDevice,
        query: &RangeQuery,
    ) -> Result<Vec<Point>, MetricsError> {
        self.faults.admit().await?;
        Ok(lock(&self.series)
            .gpu
            .get(&(device.clone(), metric))
            .map(|points| {
                points
                    .iter()
                    .filter(|point| query.contains(point.at))
                    .copied()
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn serving_now(
        &self,
        metric: ServingMetric,
        model: &ModelId,
    ) -> Result<Reading, MetricsError> {
        self.faults.admit().await?;
        Ok(lock(&self.series)
            .serving
            .get(&(model.clone(), metric))
            .map_or(Reading::NoData, |value| Reading::Value(*value)))
    }

    async fn cluster_now(&self) -> Result<ClusterSnapshot, MetricsError> {
        self.faults.admit().await?;
        Ok(lock(&self.series).cluster.clone())
    }

    async fn cluster_range(
        &self,
        metric: ClusterMetric,
        query: &RangeQuery,
    ) -> Result<Vec<Point>, MetricsError> {
        self.faults.admit().await?;
        Ok(lock(&self.series)
            .totals
            .get(&metric)
            .map(|points| {
                points
                    .iter()
                    .filter(|point| query.contains(point.at))
                    .copied()
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn gpu_memory_by_pod(
        &self,
        _window: std::time::Duration,
    ) -> Result<Vec<PodGpuMemory>, MetricsError> {
        self.faults.admit().await?;
        Ok(lock(&self.series).pods.clone())
    }
}

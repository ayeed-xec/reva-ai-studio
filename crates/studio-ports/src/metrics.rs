//! GPU and model-serving measurements read from Prometheus.

use std::time::Duration;

use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;

use crate::gpu::{GpuDevice, NodeName};
use crate::inference::ModelId;
use crate::value::InvalidValue;

/// Typed GPU and serving measurements. A series that does not exist is
/// [`Reading::NoData`] or an empty range, never zero.
///
/// ```
/// use studio_ports::fakes::RecordedMetrics;
/// use studio_ports::gpu::{GpuDevice, NodeName};
/// use studio_ports::metrics::{GpuMetric, MetricsSource, Reading};
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let metrics = RecordedMetrics::new();
/// let device = GpuDevice::whole(NodeName::new("worker-2")?, 0);
/// let readings = metrics.gpu_now(GpuMetric::Utilisation, &[device]).await?;
/// assert_eq!(readings[0].reading, Reading::NoData);
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait MetricsSource: Send + Sync {
    /// The latest value of `metric` for each device, in the order given.
    async fn gpu_now(
        &self,
        metric: GpuMetric,
        devices: &[GpuDevice],
    ) -> Result<Vec<GpuReading>, MetricsError>;

    /// The values of `metric` for `device` over `query`, oldest first.
    async fn gpu_range(
        &self,
        metric: GpuMetric,
        device: &GpuDevice,
        query: &RangeQuery,
    ) -> Result<Vec<Point>, MetricsError>;

    /// The latest value of a serving metric for `model`.
    async fn serving_now(
        &self,
        metric: ServingMetric,
        model: &ModelId,
    ) -> Result<Reading, MetricsError>;

    /// Every GPU unit and node the metrics service sees now, with who holds
    /// each unit and which pods use the most memory on each node.
    async fn cluster_now(&self) -> Result<ClusterSnapshot, MetricsError>;

    /// The values of a cluster-wide total over `query`, oldest first.
    async fn cluster_range(
        &self,
        metric: ClusterMetric,
        query: &RangeQuery,
    ) -> Result<Vec<Point>, MetricsError>;

    /// GPU memory each pod held, summed over the `window` before now.
    async fn gpu_memory_by_pod(&self, window: Duration) -> Result<Vec<PodGpuMemory>, MetricsError>;
}

/// A cluster-wide total kept as history.
///
/// ```
/// use studio_ports::metrics::ClusterMetric;
///
/// assert_ne!(ClusterMetric::GpuMemoryUsed, ClusterMetric::GpuMemoryTotal);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClusterMetric {
    /// GPU memory in use or reserved on every unit, in bytes.
    GpuMemoryUsed,
    /// GPU memory on every unit, in bytes.
    GpuMemoryTotal,
    /// Memory in use on the nodes that have GPUs, in bytes.
    GpuNodeMemoryUsed,
    /// Share of CPU time spent busy across every node, from 0 to 100.
    CpuBusy,
}

/// What the metrics service sees across the cluster at one moment.
///
/// ```
/// use studio_ports::metrics::ClusterSnapshot;
///
/// let empty = ClusterSnapshot::default();
/// assert!(empty.gpus.is_empty() && !empty.serving_collected);
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClusterSnapshot {
    /// Each GPU unit, a whole GPU or a MIG slice.
    pub gpus: Vec<GpuUnit>,
    /// Each node with memory and CPU readings.
    pub nodes: Vec<NodeUsage>,
    /// Whether the model servers' own metrics are collected at all.
    pub serving_collected: bool,
}

/// One GPU unit as the metrics service sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct GpuUnit {
    /// The unit.
    pub device: GpuDevice,
    /// The GPU's product name, such as `NVIDIA RTX PRO 6000`.
    pub product: Option<String>,
    /// The MIG profile of a slice, such as `2g.48gb`.
    pub profile: Option<String>,
    /// Memory in use by programs, in bytes.
    pub memory_used_bytes: Reading,
    /// Memory free, in bytes.
    pub memory_free_bytes: Reading,
    /// Memory the driver keeps for itself, in bytes.
    pub memory_reserved_bytes: Reading,
    /// Share of time the unit's engines were busy, from 0 to 100.
    pub activity_percent: Reading,
    /// Temperature in degrees Celsius.
    pub temperature_celsius: Reading,
    /// Power draw in watts.
    pub power_watts: Reading,
    /// The pods holding the unit; empty when no pod holds it.
    pub holders: Vec<PodName>,
}

/// A pod and the container in it.
///
/// ```
/// use studio_ports::metrics::PodName;
///
/// let pod = PodName { namespace: "reva-inference".to_owned(), pod: "student-llm-0".to_owned(), container: None };
/// assert_eq!(pod.namespace, "reva-inference");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PodName {
    /// The pod's namespace.
    pub namespace: String,
    /// The pod's name.
    pub pod: String,
    /// The container, when the metric names one.
    pub container: Option<String>,
}

/// Memory and CPU on one node.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeUsage {
    /// The node.
    pub node: NodeName,
    /// Memory installed, in bytes.
    pub memory_total_bytes: Reading,
    /// Memory programs can still take, in bytes.
    pub memory_available_bytes: Reading,
    /// Share of CPU time spent busy over five minutes, from 0 to 100.
    pub cpu_busy_percent: Reading,
    /// Logical CPUs.
    pub cpu_count: Reading,
    /// The pods using the most memory, largest first.
    pub top_pods: Vec<PodMemory>,
}

/// The memory one pod uses.
#[derive(Debug, Clone, PartialEq)]
pub struct PodMemory {
    /// The pod.
    pub pod: PodName,
    /// Its working set, in bytes.
    pub memory_bytes: f64,
}

/// The GPU memory one pod held over a window.
#[derive(Debug, Clone, PartialEq)]
pub struct PodGpuMemory {
    /// The pod.
    pub pod: PodName,
    /// Memory held, summed over time, in byte-hours.
    pub byte_hours: f64,
}

/// A per-device GPU measurement.
///
/// ```
/// use studio_ports::metrics::GpuMetric;
///
/// assert_ne!(GpuMetric::Utilisation, GpuMetric::MemoryUsed);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GpuMetric {
    /// Share of time the GPU was busy, from 0 to 100.
    Utilisation,
    /// Framebuffer memory in use, in bytes.
    MemoryUsed,
    /// Temperature in degrees Celsius.
    Temperature,
    /// Power draw in watts.
    Power,
}

/// A per-model serving measurement.
///
/// ```
/// use studio_ports::metrics::ServingMetric;
///
/// assert_ne!(ServingMetric::RequestsRunning, ServingMetric::RequestsWaiting);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ServingMetric {
    /// The median time to first token over five minutes, in seconds.
    TimeToFirstTokenP50,
    /// The 95th percentile time to first token over five minutes, in seconds.
    TimeToFirstTokenP95,
    /// The 95th percentile time from request to last token over five minutes,
    /// in seconds.
    RequestLatencyP95,
    /// Tokens generated per second over five minutes.
    GenerationTokensPerSecond,
    /// Requests the engine is working on.
    RequestsRunning,
    /// Requests queued in the engine.
    RequestsWaiting,
}

/// One measured value, or the absence of a series.
///
/// ```
/// use studio_ports::metrics::Reading;
///
/// assert_ne!(Reading::Value(0.0), Reading::NoData);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reading {
    /// The series exists and has this value.
    Value(f64),
    /// There is no series for this device or model.
    NoData,
}

/// The reading for one device.
///
/// ```
/// use studio_ports::gpu::{GpuDevice, NodeName};
/// use studio_ports::metrics::{GpuReading, Reading};
///
/// let reading = GpuReading {
///     device: GpuDevice::whole(NodeName::new("worker-2")?, 0),
///     reading: Reading::Value(87.0),
/// };
/// assert_eq!(reading.reading, Reading::Value(87.0));
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct GpuReading {
    /// The device measured.
    pub device: GpuDevice,
    /// Its value, or no data.
    pub reading: Reading,
}

/// One sample of a range.
///
/// ```
/// use studio_ports::metrics::Point;
/// use time::OffsetDateTime;
///
/// let point = Point { at: OffsetDateTime::UNIX_EPOCH, value: 41.5 };
/// assert_eq!(point.value, 41.5);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// When the sample was taken.
    pub at: OffsetDateTime,
    /// The sampled value.
    pub value: f64,
}

/// A time window and sample step that always ends after it starts.
///
/// ```
/// use std::time::Duration;
/// use studio_ports::metrics::RangeQuery;
/// use time::OffsetDateTime;
///
/// let start = OffsetDateTime::UNIX_EPOCH;
/// let end = start + Duration::from_secs(3600);
/// assert!(RangeQuery::new(start, end, Duration::from_secs(60)).is_ok());
/// assert!(RangeQuery::new(end, start, Duration::from_secs(60)).is_err());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RangeQuery {
    start: OffsetDateTime,
    end: OffsetDateTime,
    step: Duration,
}

impl RangeQuery {
    /// Accepts a window that ends after it starts and a step longer than zero.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidValue`] when the window is empty or reversed, or the
    /// step is zero.
    pub fn new(
        start: OffsetDateTime,
        end: OffsetDateTime,
        step: Duration,
    ) -> Result<Self, InvalidValue> {
        if end <= start {
            return Err(InvalidValue::new(
                "time range",
                format!("{start} to {end}"),
                "it must end after it starts",
            ));
        }
        if step.is_zero() {
            return Err(InvalidValue::new(
                "time range step",
                "0s",
                "it must be longer than zero",
            ));
        }
        Ok(Self { start, end, step })
    }

    /// The first instant of the window.
    #[must_use]
    pub fn start(&self) -> OffsetDateTime {
        self.start
    }

    /// The last instant of the window.
    #[must_use]
    pub fn end(&self) -> OffsetDateTime {
        self.end
    }

    /// The spacing between samples.
    #[must_use]
    pub fn step(&self) -> Duration {
        self.step
    }

    /// Whether `at` falls inside the window, both ends included.
    #[must_use]
    pub fn contains(&self, at: OffsetDateTime) -> bool {
        self.start <= at && at <= self.end
    }
}

/// Why a metrics query failed.
///
/// ```
/// use studio_ports::metrics::MetricsError;
///
/// let error = MetricsError::Unavailable("connection refused".to_owned());
/// assert!(error.to_string().contains("connection refused"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MetricsError {
    /// Prometheus could not be reached or answered with a server error.
    #[error("the metrics service could not be reached ({0}); panels show no data until it answers")]
    Unavailable(String),
    /// Prometheus refused the query.
    #[error("the metrics service refused a query ({0}); report this to the REVA AI Studio team")]
    Rejected(String),
}

mod api;
mod cluster;
mod promql;

use std::collections::HashMap;

use async_trait::async_trait;
use studio_auth::secret::SecretString;
use studio_ports::gpu::GpuDevice;
use studio_ports::inference::ModelId;
use studio_ports::metrics::{
    ClusterMetric, ClusterSnapshot, GpuMetric, GpuReading, MetricsError, MetricsSource,
    PodGpuMemory, PodName, Point, RangeQuery, Reading, ServingMetric,
};
use url::Url;

pub use api::InvalidEndpoint;
use api::PrometheusApi;

pub struct PrometheusSource {
    api: PrometheusApi,
}

impl PrometheusSource {
    pub fn new(
        http: reqwest::Client,
        endpoint: &Url,
        token: SecretString,
    ) -> Result<Self, InvalidEndpoint> {
        Ok(Self {
            api: PrometheusApi::new(http, endpoint, token)?,
        })
    }
}

#[async_trait]
impl MetricsSource for PrometheusSource {
    async fn gpu_now(
        &self,
        metric: GpuMetric,
        devices: &[GpuDevice],
    ) -> Result<Vec<GpuReading>, MetricsError> {
        let latest: HashMap<GpuDevice, f64> = self
            .api
            .instant(&promql::gpu_by_device(metric))
            .await?
            .into_iter()
            .filter_map(|sample| {
                let value = promql::in_port_unit(metric, sample.value);
                Some((promql::device(&sample.labels)?, value))
            })
            .collect();
        Ok(devices
            .iter()
            .map(|device| GpuReading {
                device: device.clone(),
                reading: latest
                    .get(device)
                    .map_or(Reading::NoData, |value| Reading::Value(*value)),
            })
            .collect())
    }

    async fn gpu_range(
        &self,
        metric: GpuMetric,
        device: &GpuDevice,
        query: &RangeQuery,
    ) -> Result<Vec<Point>, MetricsError> {
        let series = self
            .api
            .range(&promql::gpu_by_device(metric), query)
            .await?
            .into_iter()
            .find(|series| promql::device(&series.labels).as_ref() == Some(device));
        Ok(series
            .map(|series| {
                series
                    .points
                    .into_iter()
                    .map(|point| Point {
                        value: promql::in_port_unit(metric, point.value),
                        ..point
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn serving_now(
        &self,
        metric: ServingMetric,
        model: &ModelId,
    ) -> Result<Reading, MetricsError> {
        let samples = self.api.instant(&promql::serving(metric, model)).await?;
        Ok(samples
            .first()
            .map_or(Reading::NoData, |sample| Reading::Value(sample.value)))
    }

    async fn cluster_now(&self) -> Result<ClusterSnapshot, MetricsError> {
        cluster::read(&self.api).await
    }

    async fn cluster_range(
        &self,
        metric: ClusterMetric,
        query: &RangeQuery,
    ) -> Result<Vec<Point>, MetricsError> {
        Ok(self
            .api
            .range(&promql::cluster_total(metric), query)
            .await?
            .into_iter()
            .next()
            .map(|series| {
                series
                    .points
                    .into_iter()
                    .map(|point| Point {
                        value: promql::cluster_total_in_port_unit(metric, point.value),
                        ..point
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn gpu_memory_by_pod(
        &self,
        window: std::time::Duration,
    ) -> Result<Vec<PodGpuMemory>, MetricsError> {
        Ok(self
            .api
            .instant(&promql::gpu_memory_by_pod(window))
            .await?
            .into_iter()
            .filter_map(|sample| {
                Some(PodGpuMemory {
                    pod: PodName {
                        namespace: sample.labels.get(promql::NAMESPACE_LABEL)?.clone(),
                        pod: sample.labels.get(promql::POD_LABEL)?.clone(),
                        container: None,
                    },
                    byte_hours: sample.value * promql::BYTES_PER_MEBIBYTE,
                })
            })
            .collect())
    }
}

#![forbid(unsafe_code)]

use std::time::Duration;

pub mod langfuse;

pub use prometheus::IntCounter;

use prometheus::{
    Histogram, HistogramOpts, HistogramVec, IntCounterVec, IntGauge, Opts, Registry, TextEncoder,
};

#[derive(Debug, thiserror::Error)]
pub enum MetricsError {
    #[error("metric {name} could not be registered: {source}")]
    Register {
        name: &'static str,
        source: prometheus::Error,
    },
    #[error("metrics could not be encoded for scraping: {0}")]
    Encode(prometheus::Error),
}

pub struct Metrics {
    registry: Registry,
    requests: IntCounterVec,
    request_seconds: HistogramVec,
    queued_jobs: IntGauge,
    job_lag_seconds: Histogram,
    langfuse_dropped: IntCounter,
}

impl Metrics {
    pub fn new() -> Result<Self, MetricsError> {
        let registry = Registry::new();
        let requests = IntCounterVec::new(
            Opts::new(
                "studio_http_requests_total",
                "HTTP requests answered, by plugin, method and status",
            ),
            &["plugin", "method", "status"],
        )
        .map_err(|source| register_error("studio_http_requests_total", source))?;
        let request_seconds = HistogramVec::new(
            HistogramOpts::new(
                "studio_http_request_duration_seconds",
                "Time to answer an HTTP request, by plugin",
            ),
            &["plugin"],
        )
        .map_err(|source| register_error("studio_http_request_duration_seconds", source))?;
        let queued_jobs = IntGauge::new("studio_jobs_queued", "Jobs waiting to run")
            .map_err(|source| register_error("studio_jobs_queued", source))?;
        let job_lag_seconds = Histogram::with_opts(HistogramOpts::new(
            "studio_job_lag_seconds",
            "Delay between a job becoming due and the runner starting it",
        ))
        .map_err(|source| register_error("studio_job_lag_seconds", source))?;

        register(&registry, "studio_http_requests_total", requests.clone())?;
        register(
            &registry,
            "studio_http_request_duration_seconds",
            request_seconds.clone(),
        )?;
        let langfuse_dropped = IntCounter::new(
            "studio_langfuse_dropped_total",
            "Model-call traces dropped because Langfuse was slow, down or refused them",
        )
        .map_err(|source| register_error("studio_langfuse_dropped_total", source))?;
        register(&registry, "studio_jobs_queued", queued_jobs.clone())?;
        register(
            &registry,
            "studio_langfuse_dropped_total",
            langfuse_dropped.clone(),
        )?;
        register(&registry, "studio_job_lag_seconds", job_lag_seconds.clone())?;

        Ok(Self {
            registry,
            requests,
            request_seconds,
            queued_jobs,
            job_lag_seconds,
            langfuse_dropped,
        })
    }

    pub fn observe_request(&self, plugin: &str, method: &str, status: u16, elapsed: Duration) {
        self.requests
            .with_label_values(&[plugin, method, &status.to_string()])
            .inc();
        self.request_seconds
            .with_label_values(&[plugin])
            .observe(elapsed.as_secs_f64());
    }

    pub fn set_queued_jobs(&self, count: i64) {
        self.queued_jobs.set(count);
    }

    pub fn observe_job_lag(&self, lag: Duration) {
        self.job_lag_seconds.observe(lag.as_secs_f64());
    }

    pub fn langfuse_dropped(&self) -> IntCounter {
        self.langfuse_dropped.clone()
    }

    pub fn render(&self) -> Result<String, MetricsError> {
        TextEncoder::new()
            .encode_to_string(&self.registry.gather())
            .map_err(MetricsError::Encode)
    }
}

fn register_error(name: &'static str, source: prometheus::Error) -> MetricsError {
    MetricsError::Register { name, source }
}

fn register<C>(registry: &Registry, name: &'static str, collector: C) -> Result<(), MetricsError>
where
    C: prometheus::core::Collector + 'static,
{
    registry
        .register(Box::new(collector))
        .map_err(|source| register_error(name, source))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Metrics, MetricsError};

    #[test]
    fn reports_requests_by_plugin_method_and_status() -> Result<(), MetricsError> {
        let metrics = Metrics::new()?;
        metrics.observe_request("labs", "POST", 201, Duration::from_millis(12));
        metrics.observe_request("labs", "POST", 201, Duration::from_millis(30));

        let text = metrics.render()?;

        assert!(
            text.contains(
                r#"studio_http_requests_total{method="POST",plugin="labs",status="201"} 2"#
            )
        );
        assert!(text.contains(r#"studio_http_request_duration_seconds_count{plugin="labs"} 2"#));
        Ok(())
    }

    #[test]
    fn reports_queue_depth_and_job_lag() -> Result<(), MetricsError> {
        let metrics = Metrics::new()?;
        metrics.set_queued_jobs(7);
        metrics.observe_job_lag(Duration::from_secs(3));

        let text = metrics.render()?;

        assert!(text.contains("studio_jobs_queued 7"));
        assert!(text.contains("studio_job_lag_seconds_sum 3"));
        Ok(())
    }
}

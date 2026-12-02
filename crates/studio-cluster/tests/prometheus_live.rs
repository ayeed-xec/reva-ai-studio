#![cfg(feature = "live")]

use std::env;
use std::error::Error;
use std::path::PathBuf;
use std::time::Duration;

use studio_auth::secret::SecretString;
use studio_cluster::prometheus::PrometheusSource;
use studio_ports::contract::metrics::{self, MetricsFixture};
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::inference::ModelId;
use studio_ports::metrics::{GpuMetric, RangeQuery};
use time::OffsetDateTime;
use url::Url;

fn required(name: &str) -> Result<String, Box<dyn Error>> {
    env::var(name).map_err(|_| format!("set {name} to run the live Prometheus test").into())
}

#[tokio::test]
async fn cluster_prometheus_meets_the_metrics_contract() -> Result<(), Box<dyn Error>> {
    let endpoint = Url::parse(&required("STUDIO_PROMETHEUS_URL")?)?;
    let token = SecretString::from_file(&PathBuf::from(required("STUDIO_CLUSTER_TOKEN_FILE")?))?;
    let node = NodeName::new(required("STUDIO_LIVE_GPU_NODE")?)?;
    let source = PrometheusSource::new(reqwest::Client::new(), &endpoint, token)?;
    let now = OffsetDateTime::now_utc();
    let fixture = MetricsFixture {
        metric: GpuMetric::Temperature,
        present: GpuDevice::whole(node.clone(), 0),
        absent: GpuDevice::whole(node, 63),
        window: RangeQuery::new(now - Duration::from_secs(600), now, Duration::from_secs(60))?,
        model: ModelId::new("student-chat")?,
    };

    metrics::run(&source, &fixture).await?;
    Ok(())
}

use axum::http::StatusCode;
use studio_auth::secret::SecretString;
use studio_cluster::prometheus::PrometheusSource;
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::metrics::{GpuMetric, MetricsError, MetricsSource};
use tokio::net::TcpListener;
use url::Url;

use crate::fake::{FakePrometheus, Fixture, SERVICE_TOKEN, TestResult, http_client};

async fn read_power(source: &PrometheusSource) -> TestResult<Option<MetricsError>> {
    let device = GpuDevice::whole(NodeName::new("worker-2")?, 0);
    Ok(source.gpu_now(GpuMetric::Power, &[device]).await.err())
}

#[tokio::test]
async fn refused_token_is_reported_as_a_token_problem() -> TestResult {
    let prometheus = FakePrometheus::start(Vec::new()).await?;

    let error = read_power(&prometheus.source_with_token("revoked-fixture-token")?).await?;

    assert!(
        matches!(&error, Some(MetricsError::Rejected(detail))
            if detail.contains("401") && detail.contains("service token")),
        "{error:?}"
    );
    Ok(())
}

#[tokio::test]
async fn refused_query_reports_the_reason_prometheus_gave() -> TestResult {
    let prometheus = FakePrometheus::start(vec![Fixture::every_query(
        StatusCode::BAD_REQUEST,
        include_str!("fixtures/bad_data.json"),
    )])
    .await?;

    let error = read_power(&prometheus.source()?).await?;

    assert!(
        matches!(&error, Some(MetricsError::Rejected(detail))
            if detail.starts_with("bad_data") && detail.contains("parse error")),
        "{error:?}"
    );
    Ok(())
}

#[tokio::test]
async fn prometheus_server_error_is_unavailable() -> TestResult {
    let prometheus = FakePrometheus::start(vec![Fixture::every_query(
        StatusCode::SERVICE_UNAVAILABLE,
        include_str!("fixtures/unavailable.json"),
    )])
    .await?;

    let error = read_power(&prometheus.source()?).await?;

    assert!(
        matches!(&error, Some(MetricsError::Unavailable(detail)) if detail.contains("shutting down")),
        "{error:?}"
    );
    Ok(())
}

#[tokio::test]
async fn answer_that_is_not_a_query_result_is_unavailable() -> TestResult {
    let prometheus = FakePrometheus::start(vec![Fixture::every_query(
        StatusCode::OK,
        "<html><body>Sign in to Rancher</body></html>",
    )])
    .await?;

    let error = read_power(&prometheus.source()?).await?;

    assert!(
        matches!(&error, Some(MetricsError::Unavailable(detail)) if detail.contains("not a query result")),
        "{error:?}"
    );
    Ok(())
}

#[tokio::test]
async fn unreachable_prometheus_is_unavailable() -> TestResult {
    let listener = TcpListener::bind("localhost:0").await?;
    let endpoint = Url::parse(&format!(
        "http://localhost:{}/prometheus",
        listener.local_addr()?.port()
    ))?;
    drop(listener);
    let source =
        PrometheusSource::new(http_client()?, &endpoint, SecretString::new(SERVICE_TOKEN))?;

    let error = read_power(&source).await?;

    assert!(
        matches!(error, Some(MetricsError::Unavailable(_))),
        "{error:?}"
    );
    Ok(())
}

#[test]
fn endpoint_must_be_https_or_on_this_machine() -> TestResult {
    for endpoint in [
        "ftp://monitoring.example.org/prometheus",
        "mailto:gpu-team@example.org",
        "http://monitoring.example.org/prometheus",
        "http://10.0.0.5:9090/",
    ] {
        let refused = PrometheusSource::new(
            http_client()?,
            &Url::parse(endpoint)?,
            SecretString::new(SERVICE_TOKEN),
        );

        assert!(refused.is_err(), "{endpoint} was accepted");
    }
    Ok(())
}

#[test]
fn plain_http_is_accepted_only_on_this_machine() -> TestResult {
    for endpoint in [
        "https://monitoring.example.org/prometheus",
        "http://localhost:9090/",
        "http://127.0.0.1:9090/prometheus",
        "http://[::1]:9090/",
    ] {
        PrometheusSource::new(
            http_client()?,
            &Url::parse(endpoint)?,
            SecretString::new(SERVICE_TOKEN),
        )?;
    }
    Ok(())
}

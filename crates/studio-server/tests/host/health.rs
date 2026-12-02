use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_sample::{READ, Sample};
use studio_server::router;

use crate::support::{TestResult, answer, caller, host, request};

#[tokio::test]
async fn liveness_answers_ok() -> TestResult {
    let host = host(vec![]).await?;

    let answer = host.send(Method::GET, "/healthz", None, None).await?;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.json()?, json!({ "status": "ok" }));
    Ok(())
}

#[tokio::test]
async fn readiness_reports_a_reachable_database() -> TestResult {
    let host = host(vec![]).await?;

    let answer = host.send(Method::GET, "/readyz", None, None).await?;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(
        answer.json()?,
        json!({ "status": "ready", "checks": [{ "name": "database", "status": "ok" }] })
    );
    Ok(())
}

#[tokio::test]
async fn readiness_names_the_database_when_it_cannot_be_reached() -> TestResult {
    let host = host(vec![]).await?;
    host.state.db.close().await;

    let answer = host.send(Method::GET, "/readyz", None, None).await?;

    assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE);
    let body = answer.json()?;
    assert_eq!(body["status"], "not_ready");
    assert_eq!(body["checks"][0]["name"], "database");
    assert_eq!(body["checks"][0]["status"], "failing");
    Ok(())
}

#[tokio::test]
async fn every_response_carries_a_request_id() -> TestResult {
    let host = host(vec![]).await?;

    let answer = host.send(Method::GET, "/healthz", None, None).await?;

    assert!(!answer.request_id()?.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_request_id_set_by_the_proxy_is_kept() -> TestResult {
    let host = host(vec![]).await?;
    let mut incoming = request(Method::GET, "/healthz", None, None)?;
    incoming
        .headers_mut()
        .insert("x-request-id", "nginx-4f2a".parse()?);

    let answer = answer(&host.app, incoming).await?;

    assert_eq!(answer.request_id()?, "nginx-4f2a");
    Ok(())
}

#[tokio::test]
async fn metrics_count_requests_by_plugin_and_status() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;
    host.send(
        Method::GET,
        "/api/sample/caller",
        Some(caller(&[READ])),
        None,
    )
    .await?;

    let scrape = answer(
        &router::metrics(host.metrics.clone()),
        request(Method::GET, "/metrics", None, None)?,
    )
    .await?;

    assert_eq!(scrape.status, StatusCode::OK);
    assert!(
        scrape
            .text
            .contains(r#"studio_http_requests_total{method="GET",plugin="sample",status="200"} 1"#)
    );
    Ok(())
}

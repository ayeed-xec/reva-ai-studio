use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::secret::SecretString;
use studio_compute::names::Namespace;
use studio_compute::provider::{ComputeError, ComputeProvider};
use studio_compute::workload::WorkloadKind;
use tokio::net::TcpListener;
use url::Url;

use crate::support::fake_api::FakeKubernetes;
use crate::support::{TestResult, booked, fixture, provider, settings};

const NAMESPACED_PODS: &str = "/api/v1/namespaces/reva-finetune/pods";

fn forbidden(verb: &str, resource: &str, scope: &str) -> ComputeError {
    ComputeError::Forbidden {
        verb: verb.to_owned(),
        resource: resource.to_owned(),
        scope: scope.to_owned(),
    }
}

fn status(code: u16, reason: &str, message: &str) -> serde_json::Value {
    json!({
        "kind": "Status",
        "apiVersion": "v1",
        "metadata": {},
        "status": "Failure",
        "message": message,
        "reason": reason,
        "code": code
    })
}

#[tokio::test]
async fn a_refused_token_asks_for_the_service_token_to_be_renewed() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let provider = settings(&fake).connect_with(SecretString::new("expired-fixture-token"))?;

    let error = provider
        .gpu_nodes(&[])
        .await
        .err()
        .ok_or("the call succeeded")?;

    assert_eq!(error, ComputeError::Unauthenticated);
    assert!(
        error
            .to_string()
            .contains("renew the service account token")
    );
    Ok(())
}

#[tokio::test]
async fn forbidden_node_listing_names_the_missing_permission() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    fake.refuse(
        Method::GET,
        "/api/v1/nodes",
        StatusCode::FORBIDDEN,
        fixture("status-forbidden.json")?,
    );

    let error = provider(&fake)?
        .gpu_nodes(&[])
        .await
        .err()
        .ok_or("the call succeeded")?;

    assert_eq!(error, forbidden("list", "nodes", "the cluster"));
    assert_eq!(
        error.to_string(),
        "the service account may not list nodes in the cluster; ask the cluster administrator to grant that permission"
    );
    Ok(())
}

#[tokio::test]
async fn a_namespace_whose_pods_cannot_be_listed_is_reported_not_failed() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    fake.refuse(
        Method::GET,
        "/api/v1/namespaces/llm-serving/pods",
        StatusCode::FORBIDDEN,
        fixture("status-forbidden.json")?,
    );

    let reading = provider(&fake)?
        .gpu_nodes(&[Namespace::new("llm-serving")?])
        .await?;

    assert_eq!(reading.nodes.len(), 3);
    assert_eq!(reading.unread.len(), 1);
    assert_eq!(reading.unread[0].namespace.as_str(), "llm-serving");
    assert_eq!(
        reading.unread[0].reason,
        forbidden("list", "pods", "namespace `llm-serving`").to_string()
    );
    Ok(())
}

#[tokio::test]
async fn gpu_use_is_never_read_across_all_namespaces() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    fake.refuse(
        Method::GET,
        "/api/v1/pods",
        StatusCode::FORBIDDEN,
        fixture("status-forbidden.json")?,
    );

    let reading = provider(&fake)?.gpu_nodes(&[]).await?;

    assert_eq!(reading.unread.len(), 0);
    Ok(())
}

#[tokio::test]
async fn forbidden_create_names_the_namespace() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    fake.refuse(
        Method::POST,
        NAMESPACED_PODS,
        StatusCode::FORBIDDEN,
        fixture("status-forbidden.json")?,
    );
    let spec = booked("session-b-2340", WorkloadKind::Session, "b-2340")?;

    let error = provider(&fake)?.create_workload(&spec).await.err();

    assert_eq!(
        error,
        Some(forbidden("create", "pods", "namespace `reva-finetune`"))
    );
    Ok(())
}

#[tokio::test]
async fn forbidden_job_deletion_names_jobs_in_the_namespace() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let provider = provider(&fake)?;
    let spec = booked("finetune-b-2341", WorkloadKind::BatchJob, "b-2341")?;
    provider.create_workload(&spec).await?;
    fake.refuse(
        Method::DELETE,
        "/apis/batch/v1/namespaces/reva-finetune/jobs/finetune-b-2341",
        StatusCode::FORBIDDEN,
        fixture("status-forbidden.json")?,
    );

    let error = provider
        .delete_workload(&spec.namespace, &spec.name, Duration::from_secs(30))
        .await
        .err();

    assert_eq!(
        error,
        Some(forbidden("delete", "jobs", "namespace `reva-finetune`"))
    );
    Ok(())
}

#[tokio::test]
async fn an_invalid_workload_is_rejected_with_the_cluster_reason() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let reason = "Pod \"session-b-2342\" is invalid: spec.containers[0].resources.limits[nvidia.com/mig-2g.48gb]: Invalid value";
    fake.refuse(
        Method::POST,
        NAMESPACED_PODS,
        StatusCode::UNPROCESSABLE_ENTITY,
        status(422, "Invalid", reason),
    );
    let spec = booked("session-b-2342", WorkloadKind::Session, "b-2342")?;

    let error = provider(&fake)?.create_workload(&spec).await.err();

    assert_eq!(error, Some(ComputeError::Rejected(reason.to_owned())));
    Ok(())
}

#[tokio::test]
async fn a_failing_cluster_is_unavailable_and_names_the_call() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    fake.refuse(
        Method::GET,
        "/api/v1/nodes",
        StatusCode::SERVICE_UNAVAILABLE,
        status(503, "ServiceUnavailable", "etcdserver: request timed out"),
    );

    let error = provider(&fake)?.gpu_nodes(&[]).await.err();

    let Some(ComputeError::Unavailable(detail)) = error else {
        return Err(format!("expected Unavailable, got {error:?}").into());
    };
    assert!(detail.starts_with("list nodes in the cluster: HTTP 503"));
    assert!(detail.ends_with("etcdserver: request timed out"));
    Ok(())
}

#[tokio::test]
async fn an_unreachable_cluster_is_unavailable() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let closed = TcpListener::bind("localhost:0").await?.local_addr()?.port();
    let mut settings = settings(&fake);
    settings.base_url = Url::parse(&format!("http://localhost:{closed}"))?;
    let provider = settings.connect_with(SecretString::new("fixture-service-token"))?;

    let error = provider.gpu_nodes(&[]).await.err();

    assert!(matches!(error, Some(ComputeError::Unavailable(_))));
    Ok(())
}

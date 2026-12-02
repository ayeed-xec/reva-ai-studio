use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::secret::SecretString;
use studio_cluster::kubernetes::{
    ClusterClient, ClusterError, Eviction, Kind, ObjectRef, Preconditions, Removal, ServiceRef,
    patches,
};

use crate::recorder::{Recorder, TOKEN, TestResult};

const PROXY: &str = "/k8s/clusters/local";

async fn cluster() -> Result<(Recorder, ClusterClient), Box<dyn std::error::Error>> {
    let recorder = Recorder::start().await?;
    let root = recorder.base.join(PROXY)?;
    let client = ClusterClient::new(&root, SecretString::new(TOKEN))?;
    Ok((recorder, client))
}

fn node(name: &str) -> ObjectRef<'_> {
    ObjectRef {
        kind: Kind::NODES,
        namespace: None,
        name,
    }
}

#[tokio::test]
async fn lists_nodes_through_the_rancher_proxy_with_the_bearer_token() -> TestResult {
    let (recorder, client) = cluster().await?;
    recorder.answer(
        Method::GET,
        &format!("{PROXY}/api/v1/nodes"),
        StatusCode::OK,
        &json!({ "items": [{ "metadata": { "name": "worker-1" } }] }),
    );

    let nodes: Vec<Value> = client
        .list(Kind::NODES, None, &[("labelSelector", "pool=student")])
        .await?;

    let seen = recorder.only()?;
    assert_eq!(nodes.len(), 1);
    assert_eq!(seen.method, Method::GET);
    assert_eq!(seen.query, "labelSelector=pool%3Dstudent");
    assert_eq!(seen.authorization, format!("Bearer {TOKEN}"));
    Ok(())
}

#[tokio::test]
async fn reads_custom_resources_by_group_and_version() -> TestResult {
    let (recorder, client) = cluster().await?;
    let path = format!("{PROXY}/apis/longhorn.io/v1beta2/namespaces/longhorn-system/volumes");
    recorder.answer(Method::GET, &path, StatusCode::OK, &json!({ "items": [] }));
    let snapshots = Kind::custom("longhorn.io", "v1beta2", "snapshots", true);

    let volumes: Vec<Value> = client
        .list(Kind::LONGHORN_VOLUMES, Some("longhorn-system"), &[])
        .await?;
    let missing: Option<Value> = client
        .get(ObjectRef {
            kind: snapshots,
            namespace: Some("longhorn-system"),
            name: "snap-1",
        })
        .await?;

    let seen = recorder.seen();
    assert_eq!(volumes.len(), 0);
    assert_eq!(missing, None);
    assert_eq!(seen[0].path, path);
    assert_eq!(
        seen[1].path,
        format!("{PROXY}/apis/longhorn.io/v1beta2/namespaces/longhorn-system/snapshots/snap-1")
    );
    Ok(())
}

#[tokio::test]
async fn cordons_a_node_with_a_merge_patch() -> TestResult {
    let (recorder, client) = cluster().await?;
    let path = format!("{PROXY}/api/v1/nodes/worker-1");
    recorder.answer(
        Method::PATCH,
        &path,
        StatusCode::OK,
        &json!({ "spec": { "unschedulable": true } }),
    );

    client.patch(node("worker-1"), &patches::cordon()).await?;

    let seen = recorder.only()?;
    assert_eq!(seen.method, Method::PATCH);
    assert_eq!(seen.content_type, "application/merge-patch+json");
    assert_eq!(seen.body, json!({ "spec": { "unschedulable": true } }));
    Ok(())
}

#[tokio::test]
async fn creates_an_object_with_a_post_to_the_collection() -> TestResult {
    let (recorder, client) = cluster().await?;
    let path = format!("{PROXY}/apis/longhorn.io/v1beta2/namespaces/longhorn-system/snapshots");
    let body = json!({ "metadata": { "name": "snap-1" }, "spec": { "volume": "pvc-1" } });
    recorder.answer(Method::POST, &path, StatusCode::CREATED, &body);

    client
        .create(Kind::LONGHORN_SNAPSHOTS, Some("longhorn-system"), &body)
        .await?;

    let seen = recorder.only()?;
    assert_eq!(seen.method, Method::POST);
    assert_eq!(seen.path, path);
    assert_eq!(seen.body, body);
    Ok(())
}

#[tokio::test]
async fn applies_a_runtime_server_side_as_the_studio_field_manager() -> TestResult {
    let (recorder, client) = cluster().await?;
    let path = format!(
        "{PROXY}/apis/production-stack.vllm.ai/v1alpha1/namespaces/reva-inference/vllmruntimes/student-llm"
    );
    let desired =
        json!({ "apiVersion": "production-stack.vllm.ai/v1alpha1", "kind": "VLLMRuntime" });
    recorder.answer(Method::PATCH, &path, StatusCode::OK, &desired);

    client
        .apply(
            ObjectRef {
                kind: Kind::VLLM_RUNTIMES,
                namespace: Some("reva-inference"),
                name: "student-llm",
            },
            &desired,
        )
        .await?;

    let seen = recorder.only()?;
    assert_eq!(seen.content_type, "application/apply-patch+yaml");
    assert_eq!(seen.query, "fieldManager=reva-ai-studio&force=true");
    assert_eq!(seen.body, desired);
    Ok(())
}

#[tokio::test]
async fn deletes_only_the_object_named_in_the_preconditions() -> TestResult {
    let (recorder, client) = cluster().await?;
    let path = format!("{PROXY}/api/v1/namespaces/reva-finetune/pods/aidaptiv-u1");
    recorder.answer(
        Method::DELETE,
        &path,
        StatusCode::OK,
        &json!({ "status": "Success" }),
    );
    let removal = Removal {
        preconditions: Preconditions {
            uid: Some("uid-1".to_owned()),
            resource_version: Some("42".to_owned()),
        },
        grace_period_seconds: Some(0),
    };

    let deleted = client
        .delete(
            ObjectRef {
                kind: Kind::PODS,
                namespace: Some("reva-finetune"),
                name: "aidaptiv-u1",
            },
            &removal,
        )
        .await?;

    let seen = recorder.only()?;
    assert!(deleted);
    assert_eq!(seen.method, Method::DELETE);
    assert_eq!(
        seen.body["preconditions"],
        json!({ "uid": "uid-1", "resourceVersion": "42" })
    );
    assert_eq!(seen.body["gracePeriodSeconds"], 0);
    Ok(())
}

#[tokio::test]
async fn eviction_reports_a_disruption_budget_that_blocks_it() -> TestResult {
    let (recorder, client) = cluster().await?;
    let path = format!("{PROXY}/api/v1/namespaces/reva-inference/pods/student-llm-0/eviction");
    recorder.answer(
        Method::POST,
        &path,
        StatusCode::TOO_MANY_REQUESTS,
        &json!({ "message": "Cannot evict pod as it would violate the pod's disruption budget." }),
    );

    let eviction = client.evict("reva-inference", "student-llm-0").await?;

    let seen = recorder.only()?;
    assert_eq!(
        eviction,
        Eviction::Blocked(
            "Cannot evict pod as it would violate the pod's disruption budget.".to_owned()
        )
    );
    assert_eq!(seen.body["kind"], "Eviction");
    assert_eq!(seen.body["apiVersion"], "policy/v1");
    Ok(())
}

#[tokio::test]
async fn reads_the_tail_of_a_container_log_as_text() -> TestResult {
    let (recorder, client) = cluster().await?;
    let path = format!("{PROXY}/api/v1/namespaces/reva-inference/pods/student-router-0/log");
    recorder.answer_text(Method::GET, &path, StatusCode::OK, "started\nready\n");

    let log = client
        .logs("reva-inference", "student-router-0", Some("router"), 200)
        .await?;

    assert_eq!(log.as_deref(), Some("started\nready\n"));
    assert_eq!(recorder.only()?.query, "tailLines=200&container=router");
    Ok(())
}

#[tokio::test]
async fn reaches_a_monitoring_service_through_the_service_proxy() -> TestResult {
    let (recorder, client) = cluster().await?;
    let service: ServiceRef = "cattle-monitoring-system/alertmanager:9093".parse()?;
    let path = format!(
        "{PROXY}/api/v1/namespaces/cattle-monitoring-system/services/http:alertmanager:9093/proxy/api/v2/alerts"
    );
    recorder.answer(Method::GET, &path, StatusCode::OK, &json!([]));

    let alerts: Vec<Value> = client.service_get(&service, "/api/v2/alerts").await?;

    assert_eq!(alerts.len(), 0);
    assert_eq!(recorder.only()?.path, path);
    Ok(())
}

#[tokio::test]
async fn names_the_refusal_in_plain_words() -> TestResult {
    let (recorder, client) = cluster().await?;
    let path = format!("{PROXY}/api/v1/nodes/worker-1");
    recorder.answer(
        Method::GET,
        &path,
        StatusCode::FORBIDDEN,
        &json!({ "message": "forbidden" }),
    );
    recorder.answer(
        Method::PATCH,
        &path,
        StatusCode::CONFLICT,
        &json!({ "message": "the object has been modified" }),
    );

    let read = client.get::<Value>(node("worker-1")).await;
    let change = client.patch(node("worker-1"), &patches::uncordon()).await;

    assert!(
        matches!(read, Err(ClusterError::Forbidden(request)) if request == "read nodes `worker-1`")
    );
    assert!(matches!(change, Err(ClusterError::Changed { .. })));
    Ok(())
}

#[tokio::test]
async fn refuses_a_name_that_would_leave_the_object_path_without_calling_the_cluster() -> TestResult
{
    let (recorder, client) = cluster().await?;

    let result = client.get::<Value>(node("../../secrets")).await;

    assert!(matches!(result, Err(ClusterError::Invalid(_))));
    assert_eq!(recorder.seen().len(), 0);
    Ok(())
}

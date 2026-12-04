use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::secret::SecretString;
use studio_cluster::kubernetes::{ClusterClient, KubernetesFinetune};
use studio_compute::finetune::{FinetuneSpace, HomeClaim};
use studio_compute::provider::ComputeError;

use crate::recorder::{Recorder, TOKEN, TestResult};

const PROXY: &str = "/k8s/clusters/local";
const SPACE: &str = "/k8s/clusters/local/api/v1/namespaces/reva-finetune";
const JOBS: &str = "/k8s/clusters/local/apis/batch/v1/namespaces/reva-finetune/jobs";

async fn space() -> Result<(Recorder, KubernetesFinetune), Box<dyn std::error::Error>> {
    let recorder = Recorder::start().await?;
    let root = recorder.base.join(PROXY)?;
    let client = ClusterClient::new(&root, SecretString::new(TOKEN))?;
    Ok((recorder, KubernetesFinetune::new(client)))
}

#[tokio::test]
async fn reads_the_session_settings_and_the_template_from_their_config_maps() -> TestResult {
    let (recorder, space) = space().await?;
    recorder.answer(
        Method::GET,
        &format!("{SPACE}/configmaps/finetune-config"),
        StatusCode::OK,
        &json!({ "data": { "offload_claims": "finetune-offload-slot-1..4", "home_size": "50Gi" } }),
    );
    recorder.answer(
        Method::GET,
        &format!("{SPACE}/configmaps/finetune-pod-template"),
        StatusCode::OK,
        &json!({ "data": { "pod.yaml": "name: aidaptiv-${USER_ID}" } }),
    );

    let settings = space.settings().await?;

    assert_eq!(settings.offload_slots().len(), 4);
    assert_eq!(settings.value("home_size"), Some("50Gi"));
    assert_eq!(
        settings.template.as_deref(),
        Some("name: aidaptiv-${USER_ID}")
    );
    Ok(())
}

#[tokio::test]
async fn lists_only_the_aidaptiv_sessions_with_the_folders_they_hold() -> TestResult {
    let (recorder, space) = space().await?;
    recorder.answer(
        Method::GET,
        &format!("{SPACE}/pods"),
        StatusCode::OK,
        &json!({ "items": [
            {
                "metadata": { "name": "aidaptiv-priya" },
                "spec": { "volumes": [
                    { "name": "home", "persistentVolumeClaim": { "claimName": "finetune-home-u-priya1" } },
                    { "name": "offload", "persistentVolumeClaim": { "claimName": "finetune-offload-slot-2" } },
                    { "name": "token", "projected": {} },
                ] },
                "status": { "phase": "Running" },
            },
            { "metadata": { "name": "aidaptiv-ravi", "deletionTimestamp": "2026-12-03T10:00:00Z" }, "status": { "phase": "Succeeded" } },
            { "metadata": { "name": "ssh-gateway-0" } },
            {
                "metadata": { "name": "aidaptiv-job-1a2b-x7k2q", "labels": { "batch.kubernetes.io/job-name": "aidaptiv-job-1a2b" } },
                "spec": { "volumes": [
                    { "name": "offload", "persistentVolumeClaim": { "claimName": "finetune-offload-slot-3" } },
                ] },
                "status": { "phase": "Running" },
            },
        ] }),
    );
    recorder.answer(
        Method::GET,
        JOBS,
        StatusCode::OK,
        &json!({ "items": [
            {
                "metadata": { "name": "aidaptiv-job-1a2b" },
                "spec": { "template": { "spec": { "volumes": [
                    { "name": "offload", "persistentVolumeClaim": { "claimName": "finetune-offload-slot-3" } },
                ] } } },
                "status": {},
            },
            {
                "metadata": { "name": "aidaptiv-job-9f8e" },
                "spec": { "template": { "spec": { "volumes": [
                    { "name": "offload", "persistentVolumeClaim": { "claimName": "finetune-offload-slot-4" } },
                ] } } },
                "status": { "conditions": [ { "type": "Complete", "status": "True" } ] },
            },
            { "metadata": { "name": "nightly-backup" }, "spec": { "template": { "spec": {} } } },
        ] }),
    );

    let pods = space.session_pods().await?;

    assert_eq!(pods.len(), 4);
    assert_eq!(pods[2].name, "aidaptiv-job-1a2b");
    assert_eq!(pods[2].claims, ["finetune-offload-slot-3"]);
    assert!(!pods[2].finished);
    assert!(pods[3].finished);
    assert_eq!(
        pods[0].claims,
        ["finetune-home-u-priya1", "finetune-offload-slot-2"]
    );
    assert!(!pods[0].finished);
    assert!(!pods[0].stopping);
    assert!(pods[1].finished);
    assert!(pods[1].stopping);
    Ok(())
}

#[tokio::test]
async fn starts_a_session_by_applying_the_rendered_template_under_its_own_name() -> TestResult {
    let (recorder, space) = space().await?;
    let path = format!("{SPACE}/pods/aidaptiv-priya");
    recorder.answer(
        Method::PATCH,
        &path,
        StatusCode::CREATED,
        &json!({ "metadata": { "name": "aidaptiv-priya" } }),
    );
    let manifest = "apiVersion: v1\nkind: Pod\nmetadata:\n  name: aidaptiv-priya\n";

    space.start_pod("aidaptiv-priya", manifest).await?;

    let seen = recorder.only()?;
    assert_eq!(seen.method, Method::PATCH);
    assert_eq!(seen.path, path);
    assert_eq!(seen.content_type, "application/apply-patch+yaml");
    assert_eq!(seen.query, "fieldManager=reva-ai-studio");
    assert_eq!(seen.text, manifest);
    Ok(())
}

#[tokio::test]
async fn creates_a_missing_home_folder_with_the_configured_size_and_storage() -> TestResult {
    let (recorder, space) = space().await?;
    recorder.answer(
        Method::POST,
        &format!("{SPACE}/persistentvolumeclaims"),
        StatusCode::CREATED,
        &json!({}),
    );

    let missing = space.has_claim("finetune-home-u-priya1").await?;
    space
        .create_home(&HomeClaim {
            name: "finetune-home-u-priya1".to_owned(),
            size: "50Gi".to_owned(),
            storage_class: "longhorn".to_owned(),
        })
        .await?;

    let seen = recorder.seen();
    assert!(!missing);
    assert_eq!(
        seen[0].path,
        format!("{SPACE}/persistentvolumeclaims/finetune-home-u-priya1")
    );
    assert_eq!(seen[1].body["metadata"]["name"], "finetune-home-u-priya1");
    assert_eq!(seen[1].body["spec"]["storageClassName"], "longhorn");
    assert_eq!(
        seen[1].body["spec"]["resources"]["requests"]["storage"],
        "50Gi"
    );
    Ok(())
}

#[tokio::test]
async fn stopping_a_session_that_is_already_gone_succeeds() -> TestResult {
    let (recorder, space) = space().await?;

    space
        .stop_pod("aidaptiv-priya", Duration::from_secs(30))
        .await?;

    let seen = recorder.only()?;
    assert_eq!(seen.method, Method::DELETE);
    assert_eq!(seen.body["gracePeriodSeconds"], 30);
    Ok(())
}

#[tokio::test]
async fn a_refused_start_says_what_the_cluster_said() -> TestResult {
    let (recorder, space) = space().await?;
    recorder.answer(
        Method::PATCH,
        &format!("{SPACE}/pods/aidaptiv-priya"),
        StatusCode::UNPROCESSABLE_ENTITY,
        &json!({ "message": "metadata.name: does not match" }),
    );

    let refused = space.start_pod("aidaptiv-priya", "kind: Pod").await;

    assert!(
        matches!(&refused, Err(ComputeError::Rejected(message)) if message.contains("does not match")),
        "{refused:?}"
    );
    Ok(())
}

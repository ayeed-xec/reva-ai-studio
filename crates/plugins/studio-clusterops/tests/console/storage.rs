use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_clusterops::READ;

use crate::support::{Studio, TestResult, administrator, holding, operator, program};

const GIB: u64 = 1 << 30;
const CLAIMS: &str = "/api/v1/persistentvolumeclaims";
const HOME: &str = "/api/v1/namespaces/reva-finetune/persistentvolumeclaims/finetune-home-u-asha01";
const SHARED: &str = "/api/v1/namespaces/reva-finetune/persistentvolumeclaims/reva-datasets";
const GRAFANA: &str =
    "/api/v1/namespaces/cattle-monitoring-system/persistentvolumeclaims/reva-monitoring-grafana";
const LONGHORN: &str = "/apis/longhorn.io/v1beta2/namespaces/longhorn-system";

fn claim(namespace: &str, name: &str, volume: &str, gigabytes: u32) -> Value {
    json!({
        "metadata": { "name": name, "namespace": namespace, "uid": format!("uid-{name}") },
        "spec": { "volumeName": volume, "resources": { "requests": { "storage": format!("{gigabytes}Gi") } } },
        "status": { "phase": "Bound", "capacity": { "storage": format!("{gigabytes}Gi") } },
    })
}

fn longhorn_volume(name: &str) -> Value {
    json!({
        "metadata": { "name": name },
        "spec": { "persistentVolumeReclaimPolicy": "Delete", "csi": { "driver": "driver.longhorn.io" } },
    })
}

fn local_volume(name: &str) -> Value {
    json!({
        "metadata": { "name": name },
        "spec": { "persistentVolumeReclaimPolicy": "Retain" },
    })
}

fn cluster_storage(studio: &Studio) {
    let cluster = &studio.cluster;
    cluster.answer(
        Method::GET,
        CLAIMS,
        StatusCode::OK,
        json!({ "items": [
            claim("reva-finetune", "finetune-home-u-asha01", "pvc-home", 50),
            claim("reva-finetune", "reva-datasets", "datasets-pv", 1024),
            claim("cattle-monitoring-system", "reva-monitoring-grafana", "pvc-grafana", 10),
        ] }),
    );
    cluster.answer(
        Method::GET,
        "/api/v1/persistentvolumes",
        StatusCode::OK,
        json!({ "items": [longhorn_volume("pvc-home"), local_volume("datasets-pv"), longhorn_volume("pvc-grafana")] }),
    );
    cluster.answer(
        Method::GET,
        "/api/v1/persistentvolumes/pvc-home",
        StatusCode::OK,
        longhorn_volume("pvc-home"),
    );
    cluster.answer(
        Method::GET,
        "/api/v1/persistentvolumes/datasets-pv",
        StatusCode::OK,
        local_volume("datasets-pv"),
    );
    cluster.answer(
        Method::GET,
        "/api/v1/persistentvolumes/pvc-grafana",
        StatusCode::OK,
        longhorn_volume("pvc-grafana"),
    );
    cluster.answer(
        Method::GET,
        HOME,
        StatusCode::OK,
        claim("reva-finetune", "finetune-home-u-asha01", "pvc-home", 50),
    );
    cluster.answer(
        Method::GET,
        SHARED,
        StatusCode::OK,
        claim("reva-finetune", "reva-datasets", "datasets-pv", 1024),
    );
    cluster.answer(
        Method::GET,
        GRAFANA,
        StatusCode::OK,
        claim(
            "cattle-monitoring-system",
            "reva-monitoring-grafana",
            "pvc-grafana",
            10,
        ),
    );
    cluster.answer(
        Method::GET,
        &format!("{LONGHORN}/snapshots"),
        StatusCode::OK,
        json!({ "items": [
            { "spec": { "volume": "pvc-home" }, "status": { "creationTime": "2026-11-30T09:00:00Z" } },
            { "spec": { "volume": "pvc-home" }, "status": { "creationTime": "2026-12-01T09:00:00Z" } },
        ] }),
    );
    cluster.answer(
        Method::GET,
        &format!("{LONGHORN}/volumes"),
        StatusCode::OK,
        json!({ "items": [{
            "metadata": { "name": "pvc-home" },
            "status": { "kubernetesStatus": { "workloadsStatus": [{ "podName": "aidaptiv-asha" }] } },
        }] }),
    );
    cluster.answer(
        Method::GET,
        &format!("{LONGHORN}/nodes"),
        StatusCode::OK,
        json!({ "items": [{
            "metadata": { "name": "worker-1" },
            "status": { "diskStatus": { "disk-1": { "storageAvailable": 400 * GIB, "storageMaximum": 1000 * GIB } } },
        }] }),
    );
}

fn no_session(studio: &Studio) {
    studio.cluster.answer(
        Method::GET,
        "/api/v1/namespaces/reva-finetune/pods",
        StatusCode::OK,
        json!({ "items": [] }),
    );
}

fn expand(gigabytes: u32) -> Value {
    json!({ "kind": "expand_volume", "namespace": "reva-finetune", "volume": "finetune-home-u-asha01", "size_gib": gigabytes })
}

fn snapshot_of(volume: &str, namespace: &str) -> Value {
    json!({ "kind": "snapshot_volume", "namespace": namespace, "volume": volume })
}

fn delete_of(volume: &str) -> Value {
    json!({ "kind": "delete_volume", "namespace": "reva-finetune", "volume": volume })
}

#[tokio::test]
async fn lists_storage_with_size_use_reclaim_policy_owner_and_what_may_be_deleted() -> TestResult {
    let studio = Studio::start().await?;
    cluster_storage(&studio);
    studio.cluster.answer_rancher(
        Method::GET,
        "/users",
        StatusCode::OK,
        json!({ "data": [{ "id": "u-asha01", "username": "asha" }] }),
    );
    studio.cluster.answer(
        Method::GET,
        "/api/v1/namespaces/cattle-monitoring-system/services/http:prometheus:9090/proxy/api/v1/query",
        StatusCode::OK,
        json!({ "data": { "result": [{
            "metric": { "namespace": "reva-finetune", "persistentvolumeclaim": "finetune-home-u-asha01" },
            "value": [1_796_115_600, (12 * GIB).to_string()],
        }] } }),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(
            false,
            &holding(user, &[READ]),
            Method::GET,
            "/storage/volumes",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    let home = &body["volumes"][0];
    assert_eq!(home["owner"], "asha");
    assert_eq!(home["purpose"], "researcher_home");
    assert_eq!(home["size_gb"], 50);
    assert_eq!(home["used_gb"], 12);
    assert_eq!(home["reclaim"], "delete");
    assert_eq!(home["used_by"], json!(["aidaptiv-asha"]));
    assert_eq!(home["snapshots"], 2);
    assert_eq!(home["last_snapshot"], "2026-12-01T09:00:00Z");
    assert_eq!(home["can_delete"], true);
    let datasets = &body["volumes"][1];
    assert_eq!(datasets["reclaim"], "retain");
    assert_eq!(datasets["can_delete"], false);
    assert!(
        datasets["not_deletable_because"]
            .as_str()
            .is_some_and(|why| why.contains("shared"))
    );
    assert_eq!(datasets["can_snapshot"], false);
    assert_eq!(body["volumes"][2]["purpose"], "monitoring");
    assert_eq!(
        body["free_space"],
        json!([{ "server": "worker-1", "free_gb": 400, "total_gb": 1000 }])
    );
    Ok(())
}

#[tokio::test]
async fn previewing_a_bigger_home_folder_shows_the_patch_and_that_it_cannot_shrink_back()
-> TestResult {
    let studio = Studio::start().await?;
    cluster_storage(&studio);

    let (status, plan) = studio.preview(&expand(80)).await?;

    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["risk"], "normal");
    assert_eq!(plan["before"]["size_gb"], 50);
    assert_eq!(plan["after"]["size_gb"], 80);
    let impact = plan["impact"].to_string();
    assert!(impact.contains("never be made smaller"), "{impact}");
    assert!(impact.contains("Longhorn has 400 GB free"), "{impact}");
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn expanding_patches_the_claim_request_and_nothing_else() -> TestResult {
    let studio = Studio::start().await?;
    cluster_storage(&studio);
    studio
        .cluster
        .answer(Method::PATCH, HOME, StatusCode::OK, json!({}));
    let (_, plan) = studio.preview(&expand(80)).await?;
    let user = studio.person("Lakshmi Anand").await?;

    let (status, record) = studio
        .apply(
            &operator(user),
            false,
            &expand(80),
            &plan,
            "Large dataset",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{record}");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].method, Method::PATCH);
    assert_eq!(writes[0].path, format!("/k8s/clusters/local{HOME}"));
    assert_eq!(
        writes[0].body,
        json!({ "spec": { "resources": { "requests": { "storage": "80Gi" } } } })
    );
    Ok(())
}

#[tokio::test]
async fn expanding_is_refused_for_shrinking_other_volumes_a_missing_reason_and_lack_of_space()
-> TestResult {
    let studio = Studio::start().await?;
    cluster_storage(&studio);
    let user = studio.person("Lakshmi Anand").await?;
    let (_, plan) = studio.preview(&expand(80)).await?;

    let (shrink, shrinking) = studio.preview(&expand(40)).await?;
    let (same, _) = studio.preview(&expand(50)).await?;
    let (other, other_body) = studio
        .preview(&json!({ "kind": "expand_volume", "namespace": "reva-finetune", "volume": "reva-datasets", "size_gib": 2048 }))
        .await?;
    let (full, full_body) = studio.preview(&expand(900)).await?;
    let (no_reason, no_reason_body) = studio
        .apply(&operator(user), false, &expand(80), &plan, "", None)
        .await?;

    assert_eq!(shrink, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        shrinking["message"]
            .as_str()
            .is_some_and(|text| text.contains("never shrink"))
    );
    assert_eq!(same, StatusCode::CONFLICT);
    assert_eq!(other, StatusCode::CONFLICT);
    assert!(
        other_body["message"]
            .as_str()
            .is_some_and(|text| text.contains("home folder"))
    );
    assert_eq!(full, StatusCode::CONFLICT);
    assert!(
        full_body["message"]
            .as_str()
            .is_some_and(|text| text.contains("only 400 GB free"))
    );
    assert_eq!(no_reason, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(no_reason_body["code"], "reason_required");
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn a_dry_run_console_expands_nothing() -> TestResult {
    let studio = Studio::start().await?;
    cluster_storage(&studio);
    let (_, plan) = studio.preview(&expand(80)).await?;
    let user = studio.person("Lakshmi Anand").await?;

    let (_, record) = studio
        .apply(&operator(user), true, &expand(80), &plan, "Practice", None)
        .await?;

    assert_eq!(record["outcome"], "dry_run");
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn a_snapshot_creates_a_longhorn_snapshot_object_for_the_backing_volume() -> TestResult {
    let studio = Studio::start().await?;
    cluster_storage(&studio);
    studio.cluster.answer(
        Method::POST,
        &format!("{LONGHORN}/snapshots"),
        StatusCode::CREATED,
        json!({}),
    );
    let action = snapshot_of("finetune-home-u-asha01", "reva-finetune");

    let (status, plan) = studio.preview(&action).await?;
    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["before"]["snapshots"], 2);
    assert_eq!(plan["after"]["snapshots"], 3);
    let user = studio.person("Lakshmi Anand").await?;
    let (status, record) = studio
        .apply(
            &operator(user),
            false,
            &action,
            &plan,
            "Before cleanup",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{record}");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].method, Method::POST);
    assert_eq!(
        writes[0].path,
        format!("/k8s/clusters/local{LONGHORN}/snapshots")
    );
    assert_eq!(writes[0].body["kind"], "Snapshot");
    assert_eq!(
        writes[0].body["spec"],
        json!({ "volume": "pvc-home", "createSnapshot": true })
    );
    assert_eq!(
        writes[0].body["metadata"]["name"],
        "studio-finetune-home-u-asha01-20261201-0900"
    );
    Ok(())
}

#[tokio::test]
async fn a_snapshot_is_refused_for_storage_that_is_not_in_longhorn() -> TestResult {
    let studio = Studio::start().await?;
    cluster_storage(&studio);

    let (status, body) = studio
        .preview(&snapshot_of("reva-datasets", "reva-finetune"))
        .await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|text| text.contains("not stored in Longhorn"))
    );
    Ok(())
}

#[tokio::test]
async fn deleting_a_home_folder_warns_about_erasure_and_missing_snapshots() -> TestResult {
    let studio = Studio::start().await?;
    cluster_storage(&studio);
    no_session(&studio);

    let (status, plan) = studio.preview(&delete_of("finetune-home-u-asha01")).await?;

    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["risk"], "high");
    assert_eq!(plan["confirm_by_typing"], "finetune-home-u-asha01");
    let impact = plan["impact"].to_string();
    assert!(impact.contains("every file in it is erased"), "{impact}");
    assert!(impact.contains("2 snapshot(s)"), "{impact}");
    assert!(
        impact.contains("Never delete storage during routine cleanup"),
        "{impact}"
    );
    Ok(())
}

#[tokio::test]
async fn deleting_needs_the_high_risk_permission_and_the_typed_name_then_deletes_that_claim()
-> TestResult {
    let studio = Studio::start().await?;
    cluster_storage(&studio);
    no_session(&studio);
    studio
        .cluster
        .answer(Method::DELETE, HOME, StatusCode::OK, json!({}));
    let action = delete_of("finetune-home-u-asha01");
    let (_, plan) = studio.preview(&action).await?;
    let user = studio.person("Lakshmi Anand").await?;

    let (without_permission, body) = studio
        .apply(
            &operator(user),
            false,
            &action,
            &plan,
            "Left",
            Some("finetune-home-u-asha01"),
        )
        .await?;
    let (wrong_name, _) = studio
        .apply(
            &administrator(user),
            false,
            &action,
            &plan,
            "Left",
            Some("home"),
        )
        .await?;
    let (no_reason, _) = studio
        .apply(
            &administrator(user),
            false,
            &action,
            &plan,
            " ",
            Some("finetune-home-u-asha01"),
        )
        .await?;
    assert_eq!(studio.cluster.writes().len(), 0);
    let (practice_status, practice) = studio
        .apply(
            &administrator(user),
            true,
            &action,
            &plan,
            "Practice",
            Some("finetune-home-u-asha01"),
        )
        .await?;
    assert_eq!(studio.cluster.writes().len(), 0);
    let (status, record) = studio
        .apply(
            &administrator(user),
            false,
            &action,
            &plan,
            "Left the lab",
            Some("finetune-home-u-asha01"),
        )
        .await?;

    assert_eq!(without_permission, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "high_risk_not_allowed");
    assert_eq!(wrong_name, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(no_reason, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(practice_status, StatusCode::OK);
    assert_eq!(practice["outcome"], "dry_run");
    assert_eq!(status, StatusCode::OK, "{record}");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].method, Method::DELETE);
    assert_eq!(writes[0].path, format!("/k8s/clusters/local{HOME}"));
    assert_eq!(
        writes[0].body["preconditions"]["uid"],
        "uid-finetune-home-u-asha01"
    );
    Ok(())
}

#[tokio::test]
async fn never_deletes_shared_model_dataset_or_dashboard_storage_and_says_why() -> TestResult {
    let studio = Studio::start().await?;
    cluster_storage(&studio);

    let (shared, shared_body) = studio.preview(&delete_of("reva-datasets")).await?;
    let (dashboards, dashboards_body) = studio
        .preview(&json!({ "kind": "delete_volume", "namespace": "cattle-monitoring-system", "volume": "reva-monitoring-grafana" }))
        .await?;

    assert_eq!(shared, StatusCode::CONFLICT);
    assert_eq!(shared_body["code"], "not_allowed");
    let reason = shared_body["message"].as_str().unwrap_or_default();
    assert!(
        reason.contains("shared model, dataset or cache files"),
        "{reason}"
    );
    assert!(reason.contains("Remove a model's storage"), "{reason}");
    assert_eq!(dashboards, StatusCode::CONFLICT);
    assert!(
        dashboards_body["message"]
            .as_str()
            .is_some_and(|text| text.contains("dashboards"))
    );
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn refuses_to_delete_a_home_folder_while_a_session_still_uses_it() -> TestResult {
    let studio = Studio::start().await?;
    cluster_storage(&studio);
    let mut session = program("reva-finetune", "aidaptiv-asha", 1, "ReplicaSet");
    session["spec"]["volumes"] = json!([{ "name": "home", "persistentVolumeClaim": { "claimName": "finetune-home-u-asha01" } }]);
    studio.cluster.answer(
        Method::GET,
        "/api/v1/namespaces/reva-finetune/pods",
        StatusCode::OK,
        json!({ "items": [session] }),
    );

    let (status, body) = studio.preview(&delete_of("finetune-home-u-asha01")).await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|text| text.contains("Stop that session first"))
    );
    Ok(())
}

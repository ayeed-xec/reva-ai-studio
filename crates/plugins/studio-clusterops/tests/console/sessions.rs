use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_clusterops::READ;

use crate::support::{Studio, TestResult, administrator, holding, operator};

const PODS: &str = "/api/v1/namespaces/reva-finetune/pods";
const SESSION: &str = "/api/v1/namespaces/reva-finetune/pods/aidaptiv-priya";
const SETTINGS: &str = "/api/v1/namespaces/reva-finetune/configmaps/finetune-config";
const TEMPLATE: &str = "/api/v1/namespaces/reva-finetune/configmaps/finetune-pod-template";
const POD_YAML: &str = "image: aidaptiv:1\nresources:\n  limits:\n    cpu: \"16\"\n    memory: 96Gi\n    nvidia.com/mig-2g.48gb: 1\nuser: ${USER_ID}\nprivileged: true";

fn session_pod() -> Value {
    json!({
        "metadata": {
            "name": "aidaptiv-priya",
            "namespace": "reva-finetune",
            "uid": "uid-priya",
            "creationTimestamp": "2026-12-01T07:00:00Z",
            "labels": { "app": "aidaptiv" },
        },
        "spec": {
            "nodeName": "worker-1",
            "priority": 0,
            "containers": [{
                "name": "main",
                "resources": { "limits": { "nvidia.com/mig-2g.48gb": "1" } },
                "volumeMounts": [{ "name": "home" }, { "name": "kube-api-access-abc12" }],
            }],
            "volumes": [
                { "name": "home", "persistentVolumeClaim": { "claimName": "finetune-home-u-priya1" } },
                { "name": "kube-api-access-abc12", "projected": {} },
            ],
        },
        "status": { "phase": "Running", "containerStatuses": [{ "name": "main", "ready": true }] },
    })
}

fn stop() -> Value {
    json!({ "kind": "stop_session", "user": "priya", "force": false })
}

fn force_stop() -> Value {
    json!({ "kind": "stop_session", "user": "priya", "force": true })
}

fn running(studio: &Studio) {
    studio
        .cluster
        .answer(Method::GET, SESSION, StatusCode::OK, session_pod());
}

fn settings_map(studio: &Studio) {
    studio.cluster.answer(
        Method::GET,
        SETTINGS,
        StatusCode::OK,
        json!({ "data": { "preempt_inference": "false", "session_hours": "2" } }),
    );
}

fn template_map(studio: &Studio) {
    studio.cluster.answer(
        Method::GET,
        TEMPLATE,
        StatusCode::OK,
        json!({ "data": { "pod.yaml": POD_YAML } }),
    );
}

#[tokio::test]
async fn lists_sessions_with_gpu_share_age_home_folder_and_connect_instructions() -> TestResult {
    let studio = Studio::start().await?;
    studio.cluster.answer(
        Method::GET,
        PODS,
        StatusCode::OK,
        json!({ "items": [session_pod(), { "metadata": { "name": "finetune-ssh-0", "namespace": "reva-finetune" } }] }),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(
            false,
            &holding(user, &[READ]),
            Method::GET,
            "/sessions",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["sessions"].as_array().map(Vec::len), Some(1));
    let session = &body["sessions"][0];
    assert_eq!(session["user"], "priya");
    assert_eq!(session["state"], "Ready to connect");
    assert_eq!(session["gpu_shares"], 1);
    assert_eq!(session["gpu_label"], "GPU share (48 GB)");
    assert_eq!(session["age"], "2 hours");
    assert_eq!(session["home_folder"], "finetune-home-u-priya1");
    assert_eq!(
        session["connect_command"],
        "ssh priya@researcher.example.org -p 32222"
    );
    assert_eq!(body["connect"]["host"], "researcher.example.org");
    assert!(!body.to_string().to_lowercase().contains("password\":"));
    Ok(())
}

#[tokio::test]
async fn previewing_a_stop_says_that_files_are_kept_and_work_in_the_session_is_lost() -> TestResult
{
    let studio = Studio::start().await?;
    running(&studio);

    let (status, plan) = studio.preview(&stop()).await?;

    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["risk"], "normal");
    assert_eq!(plan["summary"], "Stop the session of priya");
    let impact = plan["impact"].to_string();
    assert!(
        impact.contains("work that was not saved is lost"),
        "{impact}"
    );
    assert!(impact.contains("finetune-home-u-priya1"), "{impact}");
    assert_eq!(plan["after"], json!({ "session": null }));
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn stopping_deletes_only_that_session_checked_against_its_identity() -> TestResult {
    let studio = Studio::start().await?;
    running(&studio);
    studio
        .cluster
        .answer(Method::DELETE, SESSION, StatusCode::OK, json!({}));
    let (_, plan) = studio.preview(&stop()).await?;
    let user = studio.person("Lakshmi Anand").await?;

    let (status, record) = studio
        .apply(
            &operator(user),
            false,
            &stop(),
            &plan,
            "Researcher asked",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{record}");
    assert_eq!(record["outcome"], "done");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].method, Method::DELETE);
    assert_eq!(writes[0].path, format!("/k8s/clusters/local{SESSION}"));
    assert_eq!(writes[0].body["preconditions"]["uid"], "uid-priya");
    assert_eq!(writes[0].body["gracePeriodSeconds"], Value::Null);
    Ok(())
}

#[tokio::test]
async fn stopping_is_refused_without_a_reason_and_a_dry_run_sends_nothing() -> TestResult {
    let studio = Studio::start().await?;
    running(&studio);
    let (_, plan) = studio.preview(&stop()).await?;
    let user = studio.person("Lakshmi Anand").await?;

    let (status, body) = studio
        .apply(&operator(user), false, &stop(), &plan, "", None)
        .await?;
    let (_, practice) = studio
        .apply(&operator(user), true, &stop(), &plan, "Practice", None)
        .await?;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "reason_required");
    assert_eq!(practice["outcome"], "dry_run");
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn forcing_a_stop_is_high_risk_needs_the_typed_name_and_skips_the_wait() -> TestResult {
    let studio = Studio::start().await?;
    running(&studio);
    studio
        .cluster
        .answer(Method::DELETE, SESSION, StatusCode::OK, json!({}));
    let (_, plan) = studio.preview(&force_stop()).await?;
    let user = studio.person("Lakshmi Anand").await?;

    let (without_permission, _) = studio
        .apply(
            &operator(user),
            false,
            &force_stop(),
            &plan,
            "Stuck",
            Some("priya"),
        )
        .await?;
    let (wrong_name, _) = studio
        .apply(
            &administrator(user),
            false,
            &force_stop(),
            &plan,
            "Stuck",
            Some("ravi"),
        )
        .await?;
    assert_eq!(studio.cluster.writes().len(), 0);
    let (status, record) = studio
        .apply(
            &administrator(user),
            false,
            &force_stop(),
            &plan,
            "Stuck",
            Some("priya"),
        )
        .await?;

    assert_eq!(plan["risk"], "high");
    assert_eq!(without_permission, StatusCode::FORBIDDEN);
    assert_eq!(wrong_name, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(status, StatusCode::OK, "{record}");
    assert_eq!(studio.cluster.writes()[0].body["gracePeriodSeconds"], 0);
    Ok(())
}

#[tokio::test]
async fn restarting_stops_waits_for_the_old_session_to_go_and_creates_a_clean_copy() -> TestResult {
    let studio = Studio::start().await?;
    studio.cluster.answer_times(
        2,
        Method::GET,
        "/api/v1/namespaces/reva-finetune/pods/aidaptiv-priya",
        StatusCode::OK,
        session_pod(),
    );
    studio
        .cluster
        .answer(Method::DELETE, SESSION, StatusCode::OK, json!({}));
    studio
        .cluster
        .answer(Method::POST, PODS, StatusCode::CREATED, json!({}));
    let action = json!({ "kind": "restart_session", "user": "priya" });
    let (status, plan) = studio.preview(&action).await?;
    assert_eq!(status, StatusCode::OK, "{plan}");
    assert!(
        plan["impact"]
            .to_string()
            .contains("does not pick up changed session settings")
    );
    let user = studio.person("Lakshmi Anand").await?;

    let (status, record) = studio
        .apply(
            &operator(user),
            false,
            &action,
            &plan,
            "Frozen terminal",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{record}");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0].method, Method::DELETE);
    assert_eq!(writes[1].method, Method::POST);
    assert_eq!(writes[1].path, format!("/k8s/clusters/local{PODS}"));
    let created = &writes[1].body;
    assert_eq!(created["metadata"]["name"], "aidaptiv-priya");
    assert_eq!(created["spec"]["nodeName"], Value::Null);
    assert_eq!(created["spec"]["volumes"].as_array().map(Vec::len), Some(1));
    Ok(())
}

#[tokio::test]
async fn changing_a_setting_patches_only_that_value_and_previews_the_difference() -> TestResult {
    let studio = Studio::start().await?;
    settings_map(&studio);
    studio
        .cluster
        .answer(Method::PATCH, SETTINGS, StatusCode::OK, json!({}));
    let action = json!({ "kind": "edit_session_settings", "changes": { "session_hours": "4" } });

    let (status, plan) = studio.preview(&action).await?;
    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["risk"], "normal");
    assert_eq!(
        plan["before"],
        json!({ "settings": { "session_hours": "2" } })
    );
    assert_eq!(
        plan["after"],
        json!({ "settings": { "session_hours": "4" } })
    );
    let user = studio.person("Lakshmi Anand").await?;
    let (status, record) = studio
        .apply(
            &operator(user),
            false,
            &action,
            &plan,
            "Longer courses",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{record}");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].method, Method::PATCH);
    assert_eq!(writes[0].body, json!({ "data": { "session_hours": "4" } }));
    Ok(())
}

#[tokio::test]
async fn letting_sessions_take_gpu_shares_from_models_is_high_risk_and_says_why() -> TestResult {
    let studio = Studio::start().await?;
    settings_map(&studio);
    let action =
        json!({ "kind": "edit_session_settings", "changes": { "preempt_inference": "true" } });

    let (_, plan) = studio.preview(&action).await?;
    let user = studio.person("Lakshmi Anand").await?;
    let (without_permission, _) = studio
        .apply(
            &operator(user),
            false,
            &action,
            &plan,
            "Need GPUs",
            Some("finetune-config"),
        )
        .await?;
    let (wrong_name, _) = studio
        .apply(
            &administrator(user),
            false,
            &action,
            &plan,
            "Need GPUs",
            Some("config"),
        )
        .await?;

    assert_eq!(plan["risk"], "high");
    assert_eq!(plan["confirm_by_typing"], "finetune-config");
    assert!(
        plan["impact"]
            .to_string()
            .contains("pauses them for students")
    );
    assert_eq!(without_permission, StatusCode::FORBIDDEN);
    assert_eq!(wrong_name, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn refuses_unknown_settings_and_non_boolean_preemption_values() -> TestResult {
    let studio = Studio::start().await?;
    settings_map(&studio);

    let (unknown, body) = studio
        .preview(&json!({ "kind": "edit_session_settings", "changes": { "shell": "bash" } }))
        .await?;
    let (invalid, _) = studio
        .preview(&json!({ "kind": "edit_session_settings", "changes": { "preempt_inference": "maybe" } }))
        .await?;

    assert_eq!(unknown, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "invalid_input");
    assert_eq!(invalid, StatusCode::UNPROCESSABLE_ENTITY);
    Ok(())
}

#[tokio::test]
async fn shows_settings_and_the_template_read_only_with_the_high_risk_flag() -> TestResult {
    let studio = Studio::start().await?;
    settings_map(&studio);
    template_map(&studio);
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(
            false,
            &holding(user, &[READ]),
            Method::GET,
            "/sessions/settings",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["settings"][0]["name"], "preempt_inference");
    assert_eq!(body["settings"][0]["high_risk"], true);
    assert_eq!(body["settings"][1]["high_risk"], false);
    assert_eq!(body["template"], POD_YAML);
    assert!(
        body["template_note"]
            .as_str()
            .is_some_and(|note| note.contains("high risk"))
    );
    Ok(())
}

#[tokio::test]
async fn changing_the_template_is_high_risk_and_patches_only_the_template_text() -> TestResult {
    let studio = Studio::start().await?;
    template_map(&studio);
    studio
        .cluster
        .answer(Method::PATCH, TEMPLATE, StatusCode::OK, json!({}));
    let edited = POD_YAML.replace("96Gi", "128Gi");
    let action = json!({ "kind": "edit_session_template", "pod_yaml": edited });

    let (status, plan) = studio.preview(&action).await?;
    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["risk"], "high");
    assert_eq!(plan["confirm_by_typing"], "finetune-pod-template");
    assert!(
        plan["impact"]
            .to_string()
            .contains("memory: 96Gi -> memory: 128Gi")
    );
    let user = studio.person("Lakshmi Anand").await?;
    let (without_permission, _) = studio
        .apply(
            &operator(user),
            false,
            &action,
            &plan,
            "More memory",
            Some("finetune-pod-template"),
        )
        .await?;
    assert_eq!(without_permission, StatusCode::FORBIDDEN);
    let (status, record) = studio
        .apply(
            &administrator(user),
            false,
            &action,
            &plan,
            "More memory",
            Some("finetune-pod-template"),
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{record}");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].body, json!({ "data": { "pod.yaml": edited } }));
    Ok(())
}

#[tokio::test]
async fn refuses_template_edits_that_touch_the_image_or_placeholders() -> TestResult {
    let studio = Studio::start().await?;
    template_map(&studio);

    let (status, body) = studio
        .preview(&json!({ "kind": "edit_session_template", "pod_yaml": POD_YAML.replace("aidaptiv:1", "other:9") }))
        .await?;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "invalid_input");
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|text| text.contains("image, command, volumes"))
    );
    Ok(())
}

#[tokio::test]
async fn capacity_shows_free_sessions_offload_slots_shares_and_drives() -> TestResult {
    let studio = Studio::start().await?;
    studio.cluster.answer(
        Method::GET,
        SETTINGS,
        StatusCode::OK,
        json!({ "data": {
            "offload_claims": "finetune-offload-slot-1..4",
            "node_label": "reva.miphi.ai/workload=researcher",
        } }),
    );
    let mut offloading = session_pod();
    offloading["spec"]["volumes"]
        .as_array_mut()
        .ok_or("the pod has no volumes")?
        .push(json!({ "name": "offload", "persistentVolumeClaim": { "claimName": "finetune-offload-slot-2" } }));
    studio.cluster.answer(
        Method::GET,
        PODS,
        StatusCode::OK,
        json!({ "items": [offloading.clone()] }),
    );
    studio.cluster.answer(
        Method::GET,
        "/api/v1/nodes",
        StatusCode::OK,
        json!({ "items": [{
            "metadata": { "name": "worker-1" },
            "status": { "allocatable": { "nvidia.com/mig-2g.48gb": "4" } },
        }] }),
    );
    studio.cluster.answer(
        Method::GET,
        "/api/v1/pods",
        StatusCode::OK,
        json!({ "items": [
            offloading,
            {
                "metadata": { "name": "researcher-llm-0", "namespace": "reva-inference" },
                "spec": { "nodeName": "worker-1", "containers": [{ "name": "vllm", "resources": { "limits": { "nvidia.com/mig-2g.48gb": "1" } } }] },
            },
            {
                "metadata": { "name": "booking-1", "namespace": "reva-finetune", "labels": { "studio.reva.edu.in/booking": "b1" } },
                "spec": { "nodeName": "worker-1", "containers": [{ "name": "workload", "resources": { "limits": { "nvidia.com/mig-2g.48gb": "1" } } }] },
            },
        ] }),
    );
    studio.cluster.answer(
        Method::GET,
        "/api/v1/namespaces/cattle-monitoring-system/services/http:prometheus:9090/proxy/api/v1/query",
        StatusCode::OK,
        json!({ "data": { "result": [{
            "metric": { "namespace": "reva-finetune", "persistentvolumeclaim": "finetune-offload-slot-2" },
            "value": [1_796_115_600, "32212254720"],
        }] } }),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(
            false,
            &holding(user, &[READ]),
            Method::GET,
            "/sessions/capacity",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["sessions"]["total"], 4);
    assert_eq!(body["sessions"]["in_use"], 1);
    assert_eq!(body["sessions"]["free"], 3);
    assert_eq!(
        body["sessions"]["holders"][1],
        json!({ "slot": "finetune-offload-slot-2", "user": "priya" })
    );
    assert_eq!(
        body["slices"],
        json!({
            "servers": ["worker-1"], "total": 4, "researcher_model": 1,
            "bookings": 1, "aidaptiv": 1, "other": 0, "free": 1,
        })
    );
    assert_eq!(body["drives"][1]["used_bytes"], 32_212_254_720_u64);
    assert_eq!(body["drives"][0]["used_bytes"], Value::Null);
    assert_eq!(
        body["dashboard"],
        "https://grafana.example.org/dashboards?query=NVMe%20Offload"
    );
    Ok(())
}

#[tokio::test]
async fn capacity_says_drive_use_is_not_reported_when_prometheus_has_no_figures() -> TestResult {
    let studio = Studio::start().await?;
    studio.cluster.answer(
        Method::GET,
        SETTINGS,
        StatusCode::OK,
        json!({ "data": { "offload_claims": "finetune-offload-slot-1,finetune-offload-slot-2" } }),
    );
    studio
        .cluster
        .answer(Method::GET, PODS, StatusCode::OK, json!({ "items": [] }));
    studio.cluster.answer(
        Method::GET,
        "/api/v1/nodes",
        StatusCode::OK,
        json!({ "items": [] }),
    );
    studio.cluster.answer(
        Method::GET,
        "/api/v1/pods",
        StatusCode::OK,
        json!({ "items": [] }),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(
            false,
            &holding(user, &[READ]),
            Method::GET,
            "/sessions/capacity",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["sessions"]["free"], 2);
    assert_eq!(
        body["drives"],
        json!([
            { "claim": "finetune-offload-slot-1", "used_bytes": null, "capacity_bytes": null },
            { "claim": "finetune-offload-slot-2", "used_bytes": null, "capacity_bytes": null },
        ])
    );
    Ok(())
}

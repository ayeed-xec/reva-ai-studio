use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_clusterops::READ;

use crate::support::{Studio, TestResult, holding, operator, program, worker};

#[tokio::test]
async fn lists_servers_with_their_group_and_gpu_shares_in_use() -> TestResult {
    let studio = Studio::start().await?;
    studio.cluster.answer(
        Method::GET,
        "/api/v1/nodes",
        StatusCode::OK,
        json!({ "items": [worker("worker-1", true)] }),
    );
    studio.cluster.answer(
        Method::GET,
        "/api/v1/pods",
        StatusCode::OK,
        json!({ "items": [
            program("reva-inference", "researcher-llm-0", 1, "ReplicaSet"),
            program("reva-finetune", "aidaptiv-priya", 2, "ReplicaSet"),
        ] }),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(false, &holding(user, &[READ]), Method::GET, "/nodes", None)
        .await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    let server = &body["servers"][0];
    assert_eq!(server["group"], "researcher");
    assert_eq!(server["takes_new_work"], false);
    assert_eq!(server["programs"], 2);
    assert_eq!(
        server["gpus"],
        json!([{ "resource": "nvidia.com/mig-2g.48gb", "label": "GPU share (48 GB)", "total": 4, "in_use": 3 }])
    );
    Ok(())
}

#[tokio::test]
async fn explains_why_a_program_is_waiting_in_plain_words() -> TestResult {
    let studio = Studio::start().await?;
    let mut pending = program("reva-inference", "student-llm-0", 1, "ReplicaSet");
    pending["status"] = json!({ "phase": "Pending" });
    studio.cluster.answer(
        Method::GET,
        "/api/v1/namespaces/reva-inference/pods/student-llm-0",
        StatusCode::OK,
        pending,
    );
    studio.cluster.answer(
        Method::GET,
        "/api/v1/namespaces/reva-inference/events",
        StatusCode::OK,
        json!({ "items": [{
            "type": "Warning",
            "reason": "FailedScheduling",
            "message": "0/5 nodes are available: 2 Insufficient nvidia.com/gpu.",
            "count": 4,
        }] }),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(
            false,
            &operator(user),
            Method::GET,
            "/troubleshoot/programs/reva-inference/student-llm-0",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["health"], "waiting");
    assert_eq!(body["events"][0]["warning"], true);
    assert_eq!(body["events"][0]["times"], 4);
    assert!(
        body["events"][0]["explanation"]
            .as_str()
            .is_some_and(|text| text.starts_with("No free GPU"))
    );
    Ok(())
}

#[tokio::test]
async fn refuses_to_open_programs_outside_the_watched_spaces() -> TestResult {
    let studio = Studio::start().await?;
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(
            false,
            &operator(user),
            Method::GET,
            "/troubleshoot/programs/kube-system/etcd-cp-1/log",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|text| text.contains("kube-system"))
    );
    Ok(())
}

#[tokio::test]
async fn reads_firing_alerts_through_the_cluster_proxy() -> TestResult {
    let studio = Studio::start().await?;
    studio.cluster.answer(
        Method::GET,
        "/api/v1/namespaces/cattle-monitoring-system/services/http:alertmanager:9093/proxy/api/v2/alerts",
        StatusCode::OK,
        json!([{
            "labels": { "alertname": "GpuHot", "severity": "warning" },
            "annotations": { "summary": "GPU 1 on worker-2 is above 85 C" },
            "startsAt": "2026-12-01T09:00:00Z",
        }]),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(
            false,
            &operator(user),
            Method::GET,
            "/monitoring/alerts",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["alerts"],
        json!([{
            "name": "GpuHot",
            "severity": "warning",
            "summary": "GPU 1 on worker-2 is above 85 C",
            "since": "2026-12-01T09:00:00Z",
        }])
    );
    Ok(())
}

#[tokio::test]
async fn walks_a_runbook_step_by_step_until_it_is_finished() -> TestResult {
    let studio = Studio::start().await?;
    let user = studio.person("Lakshmi Anand").await?;
    let caller = operator(user);

    let (status, run) = studio
        .send(
            false,
            &caller,
            Method::POST,
            "/runbooks/runs",
            Some(json!({ "runbook": "data_folders", "subject": "Priya on worker-1", "reason": "Uploads datasets" })),
        )
        .await?;
    assert_eq!(status, StatusCode::CREATED, "{run}");
    let next = format!(
        "/runbooks/runs/{}/next-step",
        run["id"].as_str().unwrap_or_default()
    );
    for _ in 0..4 {
        let (status, _) = studio
            .send(false, &caller, Method::POST, &next, None)
            .await?;
        assert_eq!(status, StatusCode::OK);
    }
    let (finished, body) = studio
        .send(false, &caller, Method::POST, &next, None)
        .await?;
    let (_, list) = studio
        .send(false, &caller, Method::GET, "/runbooks", None)
        .await?;

    assert_eq!(run["steps_done"], 0);
    assert_eq!(run["step_count"], 4);
    assert_eq!(finished, StatusCode::CONFLICT);
    assert_eq!(body["code"], "run_finished");
    assert_eq!(list["runs"][0]["steps_done"], 4);
    assert_eq!(list["runs"][0]["next_step"], serde_json::Value::Null);
    assert_eq!(list["runbooks"].as_array().map(Vec::len), Some(15));
    Ok(())
}

#[tokio::test]
async fn a_missing_cluster_permission_has_its_own_code() -> TestResult {
    let studio = Studio::start().await?;
    studio.cluster.answer(
        Method::GET,
        "/api/v1/nodes",
        StatusCode::FORBIDDEN,
        json!({ "kind": "Status", "message": "nodes is forbidden" }),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(false, &holding(user, &[READ]), Method::GET, "/nodes", None)
        .await?;

    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    assert_eq!(body["code"], "cluster_permission");
    Ok(())
}

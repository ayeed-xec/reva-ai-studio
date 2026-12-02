use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::support::{Studio, TestResult, administrator, operator, program, worker};

const NODE: &str = "/api/v1/nodes/worker-1";
const PODS: &str = "/api/v1/pods";

fn drain() -> Value {
    json!({ "kind": "drain", "server": "worker-1" })
}

fn busy_worker(studio: &Studio) {
    studio
        .cluster
        .answer(Method::GET, NODE, StatusCode::OK, worker("worker-1", false));
    studio.cluster.answer(
        Method::GET,
        PODS,
        StatusCode::OK,
        json!({ "items": [
            program("reva-inference", "researcher-llm-0", 1, "ReplicaSet"),
            program("reva-finetune", "aidaptiv-priya", 1, "ReplicaSet"),
            program("gpu-monitoring", "dcgm-exporter-x", 0, "DaemonSet"),
        ] }),
    );
}

async fn reviewed(studio: &Studio, action: Value) -> Result<Value, Box<dyn std::error::Error>> {
    let user = studio.person("Lakshmi Anand").await?;
    let (status, plan) = studio
        .send(
            false,
            &administrator(user),
            Method::POST,
            "/actions/preview",
            Some(json!({ "action": action })),
        )
        .await?;
    assert_eq!(status, StatusCode::OK, "{plan}");
    Ok(plan)
}

#[tokio::test]
async fn previewing_a_drain_names_what_moves_and_what_stays_and_asks_for_the_name() -> TestResult {
    let studio = Studio::start().await?;
    busy_worker(&studio);

    let plan = reviewed(&studio, drain()).await?;

    assert_eq!(plan["risk"], "high");
    assert_eq!(plan["confirm_by_typing"], "worker-1");
    assert_eq!(plan["summary"], "Move all work off worker-1");
    let impact = plan["impact"].to_string();
    assert!(impact.contains("2 programs are moved off"), "{impact}");
    assert!(
        impact.contains("researcher-llm-0, aidaptiv-priya"),
        "{impact}"
    );
    assert!(impact.contains("2 of them use GPUs"), "{impact}");
    assert!(impact.contains("1 system programs stay"), "{impact}");
    assert_eq!(plan["before"]["spec"]["unschedulable"], false);
    assert_eq!(plan["after"]["spec"]["unschedulable"], true);
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn refuses_a_high_risk_change_from_someone_without_that_permission() -> TestResult {
    let studio = Studio::start().await?;
    busy_worker(&studio);
    let plan = reviewed(&studio, drain()).await?;
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(
            false,
            &operator(user),
            Method::POST,
            "/actions/apply",
            Some(json!({
                "action": drain(),
                "fingerprint": plan["fingerprint"],
                "reason": "Driver update",
                "typed_name": "worker-1",
            })),
        )
        .await?;

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "high_risk_not_allowed");
    assert_eq!(studio.cluster.writes().len(), 0);
    assert_eq!(studio.recorded().await?.len(), 0);
    Ok(())
}

#[tokio::test]
async fn refuses_a_high_risk_change_until_the_name_is_typed_exactly() -> TestResult {
    let studio = Studio::start().await?;
    busy_worker(&studio);
    let plan = reviewed(&studio, drain()).await?;
    let user = studio.person("Lakshmi Anand").await?;

    let (status, body) = studio
        .send(
            false,
            &administrator(user),
            Method::POST,
            "/actions/apply",
            Some(json!({
                "action": drain(),
                "fingerprint": plan["fingerprint"],
                "reason": "Driver update",
                "typed_name": "worker-2",
            })),
        )
        .await?;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["message"],
        "Type worker-1 exactly to confirm this change."
    );
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn refuses_a_change_when_the_cluster_moved_on_since_the_review() -> TestResult {
    let studio = Studio::start().await?;
    busy_worker(&studio);
    let user = studio.person("Lakshmi Anand").await?;

    let (status, body) = studio
        .send(
            false,
            &administrator(user),
            Method::POST,
            "/actions/apply",
            Some(json!({
                "action": drain(),
                "fingerprint": "reviewed-before-a-program-started",
                "reason": "Driver update",
                "typed_name": "worker-1",
            })),
        )
        .await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "changed_since_review");
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn a_dry_run_console_checks_everything_sends_nothing_and_records_the_check() -> TestResult {
    let studio = Studio::start().await?;
    busy_worker(&studio);
    let plan = reviewed(&studio, drain()).await?;
    let user = studio.person("Lakshmi Anand").await?;

    let (status, record) = studio
        .send(
            true,
            &administrator(user),
            Method::POST,
            "/actions/apply",
            Some(json!({
                "action": drain(),
                "fingerprint": plan["fingerprint"],
                "reason": "Driver update on Friday",
                "typed_name": "worker-1",
            })),
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{record}");
    assert_eq!(record["outcome"], "dry_run");
    assert_eq!(record["by"]["display_name"], "Lakshmi Anand");
    assert_eq!(studio.cluster.writes().len(), 0);
    assert_eq!(
        studio.recorded().await?,
        [(
            "drain".to_owned(),
            "worker-1".to_owned(),
            "dry_run".to_owned()
        )]
    );
    Ok(())
}

#[tokio::test]
async fn a_drain_pauses_the_server_evicts_and_reports_programs_a_disruption_budget_keeps()
-> TestResult {
    let studio = Studio::start().await?;
    busy_worker(&studio);
    studio.cluster.answer(
        Method::PATCH,
        NODE,
        StatusCode::OK,
        worker("worker-1", true),
    );
    studio.cluster.answer(
        Method::POST,
        "/api/v1/namespaces/reva-inference/pods/researcher-llm-0/eviction",
        StatusCode::TOO_MANY_REQUESTS,
        json!({ "message": "Cannot evict pod as it would violate the pod's disruption budget." }),
    );
    studio.cluster.answer(
        Method::POST,
        "/api/v1/namespaces/reva-finetune/pods/aidaptiv-priya/eviction",
        StatusCode::CREATED,
        json!({}),
    );
    let plan = reviewed(&studio, drain()).await?;
    let user = studio.person("Lakshmi Anand").await?;

    let (status, record) = studio
        .send(
            false,
            &administrator(user),
            Method::POST,
            "/actions/apply",
            Some(json!({
                "action": drain(),
                "fingerprint": plan["fingerprint"],
                "reason": "Driver update",
                "typed_name": "worker-1",
            })),
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{record}");
    assert_eq!(record["outcome"], "partly_done");
    let detail = record["detail"].as_str().unwrap_or_default();
    assert!(detail.contains("Moved 1 programs off worker-1"), "{detail}");
    assert!(detail.contains("researcher-llm-0"), "{detail}");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 3);
    assert_eq!(writes[0].method, Method::PATCH);
    assert_eq!(writes[0].body, json!({ "spec": { "unschedulable": true } }));
    assert!(writes[1].path.ends_with("researcher-llm-0/eviction"));
    assert!(writes[2].path.ends_with("aidaptiv-priya/eviction"));
    assert_eq!(
        studio.recorded().await?,
        [(
            "drain".to_owned(),
            "worker-1".to_owned(),
            "partly_done".to_owned()
        )]
    );
    Ok(())
}

#[tokio::test]
async fn pausing_needs_no_typed_name_and_shows_in_the_history() -> TestResult {
    let studio = Studio::start().await?;
    studio
        .cluster
        .answer(Method::GET, NODE, StatusCode::OK, worker("worker-1", false));
    studio.cluster.answer(
        Method::PATCH,
        NODE,
        StatusCode::OK,
        worker("worker-1", true),
    );
    let pause = json!({ "kind": "cordon", "server": "worker-1" });
    let plan = reviewed(&studio, pause.clone()).await?;
    let user = studio.person("Ravi Kumar").await?;

    let (status, _) = studio
        .send(
            false,
            &operator(user),
            Method::POST,
            "/actions/apply",
            Some(json!({ "action": pause, "fingerprint": plan["fingerprint"], "reason": "Fan check" })),
        )
        .await?;
    let (_, history) = studio
        .send(
            false,
            &operator(user),
            Method::GET,
            "/actions/history",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(history["actions"][0]["kind"], "cordon");
    assert_eq!(history["actions"][0]["outcome"], "done");
    assert_eq!(history["actions"][0]["by"]["display_name"], "Ravi Kumar");
    assert_eq!(history["actions"][0]["reason"], "Fan check");
    Ok(())
}

#[tokio::test]
async fn says_there_is_nothing_to_change_when_a_server_is_already_paused() -> TestResult {
    let studio = Studio::start().await?;
    studio
        .cluster
        .answer(Method::GET, NODE, StatusCode::OK, worker("worker-1", true));
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(
            false,
            &operator(user),
            Method::POST,
            "/actions/preview",
            Some(json!({ "action": { "kind": "cordon", "server": "worker-1" } })),
        )
        .await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["message"], "worker-1 already takes no new work.");
    Ok(())
}

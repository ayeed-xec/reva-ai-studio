use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::support::{Studio, TestResult, administrator, operator};

const SPACE: &str = "/namespaces/reva-inference";
const ENGINES: &str =
    "/apis/production-stack.vllm.ai/v1alpha1/namespaces/reva-inference/vllmruntimes";
const ENGINE: &str =
    "/apis/production-stack.vllm.ai/v1alpha1/namespaces/reva-inference/vllmruntimes/student-llm";
const PODS: &str = "/api/v1/namespaces/reva-inference/pods";
const CACHE_POD: &str = "/api/v1/namespaces/reva-inference/pods/student-cache-7d9c8-abcde";
const ROUTER_POD: &str = "/api/v1/namespaces/reva-inference/pods/student-router-6f8b4-zzzzz";
const ENGINE_DEPLOYMENT: &str = "/apis/apps/v1/namespaces/reva-inference/deployments/student-llm";
const ENGINE_SERVICE: &str = "/api/v1/namespaces/reva-inference/services/student-llm";

fn engine(tier: &str) -> Value {
    json!({
        "apiVersion": "production-stack.vllm.ai/v1alpha1",
        "kind": "VLLMRuntime",
        "metadata": { "name": "student-llm", "namespace": "reva-inference", "labels": { "model": "qwen2.5-7b" } },
        "spec": {
            "model": { "modelURL": "/data/models/qwen2.5-7b", "enableTool": true, "toolCallParser": "hermes" },
            "vllmConfig": {
                "gpuMemoryUtilization": "0.85",
                "extraArgs": ["--served-model-name", "qwen2.5-7b"],
            },
            "deploymentConfig": {
                "replicas": 1,
                "nodeSelector": { "reva.miphi.ai/workload": tier },
            },
        },
    })
}

fn pod(name: &str, ready: bool) -> Value {
    json!({
        "metadata": { "name": name, "namespace": "reva-inference" },
        "status": { "phase": "Running", "containerStatuses": [{ "name": "main", "ready": ready }] },
    })
}

fn switch() -> Value {
    json!({
        "kind": "switch_model",
        "model": {
            "engine": "student-llm",
            "model_url": "/data/models/llama-3.1-8b",
            "served_name": "llama-3.1-8b",
            "gpu_memory_percent": 80,
            "longest_request": 8192,
            "tool_parser": null,
            "chat_template": null,
        },
    })
}

fn student_tier(studio: &Studio) {
    let cluster = &studio.cluster;
    cluster.answer(Method::GET, ENGINE, StatusCode::OK, engine("student"));
    cluster.answer(
        Method::GET,
        ENGINES,
        StatusCode::OK,
        json!({ "items": [engine("student")] }),
    );
    cluster.answer(
        Method::GET,
        "/api/v1/nodes",
        StatusCode::OK,
        json!({ "items": [{ "metadata": { "name": "worker-2", "labels": { "reva.miphi.ai/workload": "student" } } }] }),
    );
    cluster.answer(
        Method::GET,
        &format!("/apis/batch/v1{SPACE}/jobs"),
        StatusCode::OK,
        json!({ "items": [] }),
    );
    cluster.answer(
        Method::GET,
        PODS,
        StatusCode::OK,
        json!({ "items": [pod("student-cache-7d9c8-abcde", true), pod("student-router-6f8b4-zzzzz", true)] }),
    );
}

async fn preview(
    studio: &Studio,
    action: Value,
) -> Result<(StatusCode, Value), Box<dyn std::error::Error>> {
    let user = studio.person("Lakshmi Anand").await?;
    studio
        .send(
            false,
            &administrator(user),
            Method::POST,
            "/actions/preview",
            Some(json!({ "action": action })),
        )
        .await
}

async fn start(studio: &Studio, dry_run: bool) -> Result<Value, Box<dyn std::error::Error>> {
    let (_, plan) = preview(studio, switch()).await?;
    let user = studio.person("Lakshmi Anand").await?;
    let (status, record) = studio
        .send(
            dry_run,
            &administrator(user),
            Method::POST,
            "/actions/apply",
            Some(json!({
                "action": switch(),
                "fingerprint": plan["fingerprint"],
                "reason": "New term, new model",
                "typed_name": "student-llm",
            })),
        )
        .await?;
    assert_eq!(status, StatusCode::OK, "{record}");
    Ok(record)
}

async fn change_path(studio: &Studio) -> Result<String, Box<dyn std::error::Error>> {
    let id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM clusterops_serving_changes")
        .fetch_one(studio.db.db().pool())
        .await?;
    Ok(format!("/serving/changes/{id}"))
}

async fn step(
    studio: &Studio,
    path: &str,
    step: &str,
) -> Result<(StatusCode, Value), Box<dyn std::error::Error>> {
    let user = studio.person("Lakshmi Anand").await?;
    studio
        .send(
            false,
            &administrator(user),
            Method::POST,
            path,
            Some(json!({ "step": step })),
        )
        .await
}

#[tokio::test]
async fn previewing_a_switch_names_the_outage_every_step_and_the_engine_change() -> TestResult {
    let studio = Studio::start().await?;
    student_tier(&studio);

    let (status, plan) = preview(&studio, switch()).await?;

    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["risk"], "high");
    assert_eq!(plan["confirm_by_typing"], "student-llm");
    assert_eq!(plan["summary"], "Switch student-llm to llama-3.1-8b");
    let impact = plan["impact"].to_string();
    assert!(
        impact.contains("Students cannot chat for about 2-10 minutes"),
        "{impact}"
    );
    assert!(impact.contains("have not been checked yet"), "{impact}");
    assert_eq!(
        plan["steps"],
        json!([
            "Stop the engine",
            "Restart the cache server to free GPU memory",
            "Give the engine its new settings",
            "Recreate the engine so it starts with them",
            "Restart the router so it finds the engines",
            "Check that the tier answers",
        ])
    );
    assert_eq!(
        plan["before"]["spec"]["model"]["modelURL"],
        "/data/models/qwen2.5-7b"
    );
    assert_eq!(
        plan["after"]["spec"]["model"]["modelURL"],
        "/data/models/llama-3.1-8b"
    );
    assert_eq!(plan["after"]["spec"]["model"]["enableTool"], false);
    assert_eq!(
        plan["after"]["spec"]["vllmConfig"]["gpuMemoryUtilization"],
        "0.80"
    );
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn a_dry_run_switch_is_recorded_and_sends_nothing() -> TestResult {
    let studio = Studio::start().await?;
    student_tier(&studio);

    let record = start(&studio, true).await?;

    let changes: i64 = sqlx::query_scalar("SELECT count(*) FROM clusterops_serving_changes")
        .fetch_one(studio.db.db().pool())
        .await?;
    assert_eq!(record["outcome"], "dry_run");
    assert_eq!(changes, 0);
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn a_switch_runs_in_order_stops_at_a_failed_step_and_continues_to_the_end() -> TestResult {
    let studio = Studio::start().await?;
    student_tier(&studio);
    let cluster = &studio.cluster;
    cluster.answer(Method::PATCH, ENGINE, StatusCode::OK, engine("student"));
    cluster.answer(Method::DELETE, CACHE_POD, StatusCode::OK, json!({}));
    cluster.answer(
        Method::DELETE,
        ENGINE_DEPLOYMENT,
        StatusCode::INTERNAL_SERVER_ERROR,
        json!({ "message": "etcd timed out" }),
    );
    let record = start(&studio, false).await?;
    let path = change_path(&studio).await?;

    for _ in 0..3 {
        let (status, change) = step(&studio, &path, "continue").await?;
        assert_eq!(status, StatusCode::OK, "{change}");
    }
    let (_, stopped) = step(&studio, &path, "continue").await?;

    assert_eq!(record["outcome"], "done");
    assert_eq!(stopped["state"], "stopped");
    let note = stopped["note"].as_str().unwrap_or_default();
    assert!(
        note.starts_with("Stopped at step 4 of 6 (Recreate the engine so it starts with them):"),
        "{note}"
    );
    assert!(
        note.contains("Press Continue to try step 4 again"),
        "{note}"
    );
    assert!(
        note.contains("Roll back to put the previous model back"),
        "{note}"
    );
    let writes = cluster.writes();
    let calls: Vec<(Method, &str)> = writes
        .iter()
        .map(|seen| {
            (
                seen.method.clone(),
                seen.path.trim_start_matches(crate::cluster::ROOT),
            )
        })
        .collect();
    assert_eq!(
        calls,
        [
            (Method::PATCH, ENGINE),
            (Method::DELETE, CACHE_POD),
            (Method::PATCH, ENGINE),
            (Method::DELETE, ENGINE_DEPLOYMENT),
        ]
    );
    assert_eq!(
        writes[0].body,
        json!({ "spec": { "deploymentConfig": { "replicas": 0 } } })
    );
    assert_eq!(
        writes[2].body["spec"]["model"]["modelURL"],
        "/data/models/llama-3.1-8b"
    );
    assert_eq!(writes[2].body["spec"]["deploymentConfig"]["replicas"], 1);
    continues_to_the_end(&studio, &path).await
}

async fn continues_to_the_end(studio: &Studio, path: &str) -> TestResult {
    let cluster = &studio.cluster;
    cluster.answer(Method::DELETE, ENGINE_DEPLOYMENT, StatusCode::OK, json!({}));
    cluster.answer(Method::DELETE, ENGINE_SERVICE, StatusCode::OK, json!({}));
    let (_, recreated) = step(studio, path, "continue").await?;
    let (_, loading) = step(studio, path, "continue").await?;
    assert_eq!(recreated["state"], "running");
    assert_eq!(loading["waiting"], true);
    assert_eq!(
        loading["note"],
        "Step 5 of 6: Waiting for student-llm to load its model. This takes 2-10 minutes."
    );
    assert_eq!(cluster.writes().len(), 6);

    cluster.answer(
        Method::GET,
        PODS,
        StatusCode::OK,
        json!({ "items": [
            pod("student-cache-7d9c8-abcde", true),
            pod("student-router-6f8b4-zzzzz", true),
            pod("student-llm-5d9f7-x2k9q", true),
        ] }),
    );
    cluster.answer(Method::DELETE, ROUTER_POD, StatusCode::OK, json!({}));
    cluster.answer(
        Method::GET,
        &format!("{CACHE_POD}/log"),
        StatusCode::OK,
        json!("cache server ready"),
    );
    let (_, routed) = step(studio, path, "continue").await?;
    let (_, finished) = step(studio, path, "continue").await?;

    assert_eq!(routed["steps"][4]["state"], "done");
    assert_eq!(
        cluster
            .writes()
            .last()
            .map(|seen| seen.path.ends_with("student-router-6f8b4-zzzzz")),
        Some(true)
    );
    assert_eq!(finished["state"], "finished");
    assert_eq!(
        finished["note"],
        "Finished. student-llm now serves llama-3.1-8b. Chat and the model lists show it already; tell people the new model name."
    );
    let (again, _) = step(studio, path, "continue").await?;
    assert_eq!(again, StatusCode::CONFLICT);
    Ok(())
}

#[tokio::test]
async fn rolling_back_a_stopped_switch_starts_over_with_the_previous_model() -> TestResult {
    let studio = Studio::start().await?;
    student_tier(&studio);
    let cluster = &studio.cluster;
    cluster.answer(
        Method::PATCH,
        ENGINE,
        StatusCode::UNPROCESSABLE_ENTITY,
        json!({ "message": "spec.model.maxModelLen: Invalid value" }),
    );
    start(&studio, false).await?;
    let path = change_path(&studio).await?;
    let (_, stopped) = step(&studio, &path, "continue").await?;
    let user = studio.person("Ravi Kumar").await?;

    let (refused, body) = studio
        .send(
            false,
            &operator(user),
            Method::POST,
            &path,
            Some(json!({ "step": "roll_back" })),
        )
        .await?;
    let (_, rolled) = step(&studio, &path, "roll_back").await?;
    cluster.answer(Method::PATCH, ENGINE, StatusCode::OK, engine("student"));
    let (_, first) = step(&studio, &path, "continue").await?;

    assert_eq!(stopped["state"], "stopped");
    assert_eq!(refused, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "high_risk_not_allowed");
    assert_eq!(rolled["state"], "running");
    assert_eq!(rolled["rolled_back"], true);
    assert_eq!(rolled["steps"][0]["state"], "current");
    assert_eq!(first["steps"][0]["state"], "done");
    assert_eq!(
        cluster.writes().last().map(|seen| seen.body.clone()),
        Some(json!({ "spec": { "deploymentConfig": { "replicas": 0 } } }))
    );
    let wanted: Value = sqlx::query_scalar("SELECT wanted FROM clusterops_serving_changes")
        .fetch_one(studio.db.db().pool())
        .await?;
    assert_eq!(
        wanted["spec"]["model"]["modelURL"],
        "/data/models/qwen2.5-7b"
    );
    assert_eq!(
        wanted["spec"]["vllmConfig"]["extraArgs"],
        json!(["--served-model-name", "qwen2.5-7b"])
    );
    Ok(())
}

#[tokio::test]
async fn a_tier_takes_one_serving_change_at_a_time() -> TestResult {
    let studio = Studio::start().await?;
    student_tier(&studio);
    start(&studio, false).await?;
    let tune = json!({ "kind": "tune_engine", "engine": "student-llm", "gpu_memory_percent": 70, "longest_request": null });
    let (_, plan) = preview(&studio, tune.clone()).await?;
    let user = studio.person("Lakshmi Anand").await?;

    let (status, body) = studio
        .send(
            false,
            &administrator(user),
            Method::POST,
            "/actions/apply",
            Some(json!({ "action": tune, "fingerprint": plan["fingerprint"], "reason": "Leave room", "typed_name": "student-llm" })),
        )
        .await?;

    assert_eq!(plan["steps"].as_array().map(Vec::len), Some(4));
    assert!(
        plan["impact"]
            .to_string()
            .contains("the router student-router restarts")
    );
    assert_eq!(
        plan["after"]["spec"]["vllmConfig"]["gpuMemoryUtilization"],
        "0.70"
    );
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "not_allowed");
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("already has a serving change in progress"),
        "{body}"
    );
    Ok(())
}

#[tokio::test]
async fn refuses_to_copy_an_engine_into_the_other_tier() -> TestResult {
    let studio = Studio::start().await?;
    student_tier(&studio);
    let add = json!({
        "kind": "add_engine",
        "tier": "researcher",
        "copy_from": "student-llm",
        "model": {
            "engine": "researcher-llm2",
            "model_url": "/data/models/qwen2.5-7b",
            "served_name": "qwen2.5-7b",
            "gpu_memory_percent": null,
            "longest_request": null,
            "tool_parser": "hermes",
            "chat_template": null,
        },
    });

    let (status, body) = preview(&studio, add).await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "not_allowed");
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("a server label is never copied from one tier to another"),
        "{body}"
    );
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn adding_an_engine_needs_its_model_volume_and_a_free_gpu() -> TestResult {
    let studio = Studio::start().await?;
    student_tier(&studio);
    let add = json!({
        "kind": "add_engine",
        "tier": "student",
        "copy_from": "student-llm",
        "model": {
            "engine": "student-llm2",
            "model_url": "/data/models/phi-4",
            "served_name": "phi-4",
            "gpu_memory_percent": 85,
            "longest_request": null,
            "tool_parser": null,
            "chat_template": null,
        },
    });
    let (no_volume, _) = preview(&studio, add.clone()).await?;
    studio.cluster.answer(
        Method::GET,
        "/api/v1/namespaces/reva-inference/persistentvolumeclaims/student-llm2",
        StatusCode::OK,
        json!({ "metadata": { "name": "student-llm2" } }),
    );
    studio.cluster.answer(
        Method::GET,
        "/api/v1/nodes",
        StatusCode::OK,
        json!({ "items": [{
            "metadata": { "name": "worker-2", "labels": { "reva.miphi.ai/workload": "student" } },
            "status": { "allocatable": { "nvidia.com/gpu": "2" } },
        }] }),
    );
    studio.cluster.answer(
        Method::GET,
        "/api/v1/pods",
        StatusCode::OK,
        json!({ "items": [{
            "metadata": { "name": "student-llm-5d9f7-x2k9q", "namespace": "reva-inference" },
            "spec": { "nodeName": "worker-2", "containers": [{ "name": "vllm", "resources": { "limits": { "nvidia.com/gpu": "1" } } }] },
        }] }),
    );

    let (status, plan) = preview(&studio, add).await?;

    assert_eq!(no_volume, StatusCode::CONFLICT);
    assert_eq!(status, StatusCode::OK, "{plan}");
    assert!(
        plan["impact"]
            .to_string()
            .contains("one of the 1 free GPUs"),
        "{plan}"
    );
    assert_eq!(plan["after"]["metadata"]["name"], "student-llm2");
    assert_eq!(
        plan["after"]["spec"]["deploymentConfig"]["nodeSelector"],
        json!({ "reva.miphi.ai/workload": "student" })
    );
    assert_eq!(
        plan["after"]["spec"]["vllmConfig"]["extraArgs"],
        json!(["--served-model-name", "phi-4"])
    );
    assert_eq!(plan["steps"].as_array().map(Vec::len), Some(5));
    Ok(())
}

#[tokio::test]
async fn shows_each_tier_with_its_parts_engines_and_served_model() -> TestResult {
    let studio = Studio::start().await?;
    student_tier(&studio);
    studio.cluster.answer(
        Method::GET,
        "/apis/apiextensions.k8s.io/v1/customresourcedefinitions/vllmruntimes.production-stack.vllm.ai",
        StatusCode::OK,
        json!({ "metadata": { "name": "vllmruntimes.production-stack.vllm.ai" } }),
    );
    studio.cluster.answer(
        Method::GET,
        "/apis/apps/v1/namespaces/reva-inference/deployments",
        StatusCode::OK,
        json!({ "items": [
            { "metadata": { "name": "student-router" }, "spec": { "replicas": 1 }, "status": { "readyReplicas": 1 } },
            { "metadata": { "name": "student-cache" }, "spec": { "replicas": 1 }, "status": {} },
            { "metadata": { "name": "student-llm" }, "spec": { "replicas": 1 }, "status": { "readyReplicas": 1 } },
        ] }),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(false, &operator(user), Method::GET, "/serving", None)
        .await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["namespace"], "reva-inference");
    assert_eq!(body["checks"][0]["ok"], true);
    let student = &body["tiers"][0];
    assert_eq!(student["people"], "Students");
    assert_eq!(
        student["parts"],
        json!([
            { "role": "Router", "name": "student-router", "ready": 1, "wanted": 1 },
            { "role": "Cache server", "name": "student-cache", "ready": 0, "wanted": 1 },
            { "role": "Embedder", "name": "student-embed", "ready": 0, "wanted": null },
        ])
    );
    assert_eq!(student["engines"][0]["served_name"], "qwen2.5-7b");
    assert_eq!(student["engines"][0]["ready"], 1);
    assert_eq!(body["tiers"][1]["engines"], json!([]));
    Ok(())
}

#[tokio::test]
async fn lists_the_engines_when_the_engine_type_may_not_be_read() -> TestResult {
    let studio = Studio::start().await?;
    student_tier(&studio);
    studio.cluster.answer(
        Method::GET,
        "/apis/apiextensions.k8s.io/v1/customresourcedefinitions/vllmruntimes.production-stack.vllm.ai",
        StatusCode::FORBIDDEN,
        json!({ "message": "forbidden" }),
    );
    studio.cluster.answer(
        Method::GET,
        "/apis/apps/v1/namespaces/reva-inference/deployments",
        StatusCode::OK,
        json!({ "items": [] }),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(false, &operator(user), Method::GET, "/serving", None)
        .await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["checks"][0]["ok"], false);
    assert!(
        body["checks"][0]["detail"]
            .as_str()
            .is_some_and(|detail| detail.starts_with("Unknown")),
        "{body}"
    );
    assert_eq!(body["tiers"][0]["engines"][0]["served_name"], "qwen2.5-7b");
    Ok(())
}

#[tokio::test]
async fn closing_a_stopped_switch_ends_it_and_frees_the_tier_for_the_next_change() -> TestResult {
    let studio = Studio::start().await?;
    student_tier(&studio);
    studio.cluster.answer(
        Method::PATCH,
        ENGINE,
        StatusCode::UNPROCESSABLE_ENTITY,
        json!({ "message": "spec.model.maxModelLen: Invalid value" }),
    );
    start(&studio, false).await?;
    let path = change_path(&studio).await?;
    let (_, stopped) = step(&studio, &path, "continue").await?;

    let (status, closed) = step(&studio, &path, "close").await?;
    let (again, _) = step(&studio, &path, "continue").await?;
    let next = start(&studio, false).await?;

    assert_eq!(stopped["state"], "stopped");
    assert_eq!(status, StatusCode::OK, "{closed}");
    assert_eq!(closed["state"], "closed");
    assert_eq!(
        closed["note"],
        "Closed at step 1 of 6 before it finished. Check the tier on this page; the cluster may be half changed."
    );
    assert_eq!(again, StatusCode::CONFLICT);
    assert_eq!(next["outcome"], "done");
    assert_eq!(studio.cluster.writes().len(), 1);
    let recorded = studio.recorded().await?;
    assert_eq!(
        recorded
            .iter()
            .map(|(kind, _, outcome)| (kind.as_str(), outcome.as_str()))
            .collect::<Vec<_>>(),
        [
            ("switch_model", "done"),
            ("switch_model", "failed"),
            ("switch_model", "done"),
            ("switch_model", "done"),
        ]
    );
    Ok(())
}

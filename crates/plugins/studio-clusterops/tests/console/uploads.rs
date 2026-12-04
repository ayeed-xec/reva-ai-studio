use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_clusterops::Clusterops;
use studio_plugin::{Clock, EventBus, ManualClock, Plugin, PluginState};
use time::OffsetDateTime;

use crate::models::{JOBS, PODS, student_server};
use crate::support::{Studio, TestResult, administrator, operator};

const CONFIG: &str = r#"{"architectures":["LlamaForCausalLM"],"hidden_size":64,"intermediate_size":128,"num_hidden_layers":2,"num_attention_heads":4,"vocab_size":100,"torch_dtype":"bfloat16"}"#;
const TOKENIZER: &str = r#"{"version":"1.0"}"#;
const WEIGHTS: &[u8] = b"0123456789abcdef";
const RECEIVER: &str =
    "/api/v1/namespaces/reva-inference/pods/model-copy-1796115600-worker-2-x1:8080/proxy";

fn files() -> Value {
    json!([
        { "path": "config.json", "bytes": CONFIG.len() },
        { "path": "tokenizer.json", "bytes": TOKENIZER.len() },
        { "path": "model.safetensors", "bytes": WEIGHTS.len() },
    ])
}

async fn put(
    studio: &Studio,
    upload: &str,
    path: &str,
    offset: usize,
    bytes: &[u8],
) -> Result<(StatusCode, Value), Box<dyn std::error::Error>> {
    let user = studio.person("Lakshmi Anand").await?;
    studio
        .send_bytes(
            false,
            &operator(user),
            Method::PUT,
            &format!("/models/uploads/{upload}/parts?path={path}&offset={offset}"),
            Some(bytes.to_vec()),
            "application/octet-stream",
        )
        .await
}

async fn uploaded(studio: &Studio) -> Result<String, Box<dyn std::error::Error>> {
    let user = studio.person("Lakshmi Anand").await?;
    let (status, upload) = studio
        .send(
            false,
            &operator(user),
            Method::POST,
            "/models/uploads",
            Some(json!({ "folder": "tiny-llama", "files": files() })),
        )
        .await?;
    assert_eq!(status, StatusCode::CREATED, "{upload}");
    let id = upload["id"].as_str().unwrap_or_default().to_owned();
    put(studio, &id, "config.json", 0, CONFIG.as_bytes()).await?;
    put(studio, &id, "tokenizer.json", 0, TOKENIZER.as_bytes()).await?;
    put(studio, &id, "model.safetensors", 0, &WEIGHTS[..10]).await?;
    put(studio, &id, "model.safetensors", 10, &WEIGHTS[10..]).await?;
    Ok(id)
}

#[tokio::test]
async fn an_upload_arrives_in_parts_resumes_in_order_and_is_checked() -> TestResult {
    let studio = Studio::start().await?;
    let user = studio.person("Ravi Kumar").await?;
    let (refused, why) = studio
        .send(
            false,
            &operator(user),
            Method::POST,
            "/models/uploads",
            Some(json!({ "folder": "no-tokenizer", "files": [
                { "path": "config.json", "bytes": 2 },
                { "path": "model.safetensors", "bytes": 2 },
            ] })),
        )
        .await?;
    let (status, upload) = studio
        .send(
            false,
            &operator(user),
            Method::POST,
            "/models/uploads",
            Some(json!({ "folder": "tiny-llama", "files": files() })),
        )
        .await?;
    let id = upload["id"].as_str().unwrap_or_default().to_owned();
    let (first, part) = put(&studio, &id, "model.safetensors", 0, &WEIGHTS[..6]).await?;
    let (skipped, out_of_step) = put(&studio, &id, "model.safetensors", 0, &WEIGHTS[..6]).await?;
    let (too_much, _) = put(&studio, &id, "config.json", 0, &[b'x'; 400]).await?;
    let (_, halfway) = studio
        .send(false, &operator(user), Method::GET, "/models/uploads", None)
        .await?;
    put(&studio, &id, "model.safetensors", 6, &WEIGHTS[6..]).await?;
    put(&studio, &id, "tokenizer.json", 0, TOKENIZER.as_bytes()).await?;
    let (_, part_config) = put(&studio, &id, "config.json", 0, CONFIG.as_bytes()).await?;
    let (_, done) = studio
        .send(false, &operator(user), Method::GET, "/models/uploads", None)
        .await?;

    assert_eq!(refused, StatusCode::UNPROCESSABLE_ENTITY, "{why}");
    assert!(why["message"].to_string().contains("No tokenizer"), "{why}");
    assert_eq!(status, StatusCode::CREATED, "{upload}");
    assert_eq!(upload["complete"], false);
    assert_eq!(first, StatusCode::OK, "{part}");
    assert_eq!(part["received"], 6);
    assert_eq!(skipped, StatusCode::CONFLICT);
    assert_eq!(out_of_step["code"], "upload_out_of_step");
    assert_eq!(too_much, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(halfway["enabled"], true);
    assert_eq!(halfway["uploads"][0]["received_bytes"], 6);
    assert_eq!(halfway["uploads"][0]["check"], Value::Null);
    assert_eq!(part_config["received"], CONFIG.len());
    let finished = &done["uploads"][0];
    assert_eq!(finished["complete"], true, "{done}");
    assert_eq!(finished["check"]["ready"], true, "{finished}");
    assert_eq!(finished["check"]["architecture"], "LlamaForCausalLM");
    assert_eq!(finished["check"]["dtype"], "bfloat16");
    assert_eq!(finished["check"]["embedding"], false);
    Ok(())
}

fn receiver_answers(studio: &Studio) {
    studio.cluster.answer(
        Method::GET,
        PODS,
        StatusCode::OK,
        json!({ "items": [{
            "metadata": { "name": "model-copy-1796115600-worker-2-x1", "labels": { "job-name": "model-copy-1796115600-worker-2" } },
            "status": { "phase": "Running" },
        }] }),
    );
    studio.cluster.answer(
        Method::GET,
        &format!("{RECEIVER}/status"),
        StatusCode::OK,
        json!({ "exists": false, "files": {} }),
    );
    for size in [WEIGHTS.len(), TOKENIZER.len(), CONFIG.len()] {
        studio.cluster.answer_times(
            1,
            Method::PUT,
            &format!("{RECEIVER}/file"),
            StatusCode::OK,
            json!({ "accepted": size, "size": size }),
        );
    }
    studio.cluster.answer(
        Method::POST,
        &format!("{RECEIVER}/finish"),
        StatusCode::OK,
        json!({ "done": true }),
    );
    studio.cluster.answer(
        Method::DELETE,
        "/api/v1/namespaces/reva-inference/secrets/model-copy-1796115600",
        StatusCode::OK,
        json!({}),
    );
}

async fn run_copy(studio: &Studio, payload: Value) -> TestResult {
    let handlers = Clusterops::new(studio.console(false)?).jobs();
    let clock: Arc<dyn Clock> = Arc::new(ManualClock::starting_at(
        OffsetDateTime::from_unix_timestamp(1_796_115_700)?,
    ));
    let state = PluginState::new(studio.db.db().clone(), EventBus::new([]), clock);
    let handler = handlers
        .iter()
        .find(|handler| handler.kind() == "clusterops.copy_model")
        .ok_or("the copy job has no handler")?;
    handler
        .run(payload, state)
        .await
        .map_err(|error| format!("{error:?}"))?;
    Ok(())
}

#[tokio::test]
async fn a_copy_starts_a_receiver_per_server_and_the_push_sends_every_file() -> TestResult {
    let studio = Studio::start().await?;
    student_server(&studio);
    let upload = uploaded(&studio).await?;
    let action = json!({ "kind": "copy_uploaded_model", "upload": upload, "tier": "student" });
    let (status, plan) = studio.preview(&action).await?;
    studio
        .cluster
        .answer(Method::POST, JOBS, StatusCode::CREATED, json!({}));
    studio.cluster.answer(
        Method::POST,
        "/api/v1/namespaces/reva-inference/secrets",
        StatusCode::CREATED,
        json!({}),
    );
    let user = studio.person("Lakshmi Anand").await?;
    let (applied, record) = studio
        .apply(
            &administrator(user),
            false,
            &action,
            &plan,
            "New term model",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["risk"], "normal");
    assert!(plan["impact"].to_string().contains("worker-2"), "{plan}");
    assert_eq!(applied, StatusCode::OK, "{record}");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0].body["kind"], "Secret");
    assert_eq!(
        writes[0].body["stringData"]["RECEIVE_TICKET"]
            .as_str()
            .map(str::len),
        Some(64)
    );
    let job = &writes[1].body;
    assert_eq!(job["metadata"]["name"], "model-copy-1796115600-worker-2");
    assert_eq!(job["spec"]["template"]["spec"]["nodeName"], "worker-2");
    assert!(
        !job.to_string().contains(
            writes[0].body["stringData"]["RECEIVE_TICKET"]
                .as_str()
                .unwrap_or("-")
        )
    );

    let payload: Value =
        sqlx::query_scalar("SELECT payload FROM jobs WHERE kind = 'clusterops.copy_model'")
            .fetch_one(studio.db.db().pool())
            .await?;
    receiver_answers(&studio);
    run_copy(&studio, payload).await?;

    let writes = studio.cluster.writes();
    let pushed: Vec<&str> = writes
        .iter()
        .filter(|seen| seen.method == Method::PUT)
        .map(|seen| seen.path.as_str())
        .collect();
    assert_eq!(pushed.len(), 3);
    let finish = writes
        .iter()
        .find(|seen| seen.path.ends_with("/finish"))
        .ok_or("the copy never finished")?;
    assert_eq!(
        finish.body["files"],
        json!({ "config.json": CONFIG.len(), "tokenizer.json": TOKENIZER.len(), "model.safetensors": WEIGHTS.len() })
    );
    assert!(writes.iter().any(|seen| seen.method == Method::DELETE
        && seen.path.ends_with("secrets/model-copy-1796115600")));
    let (_, list) = studio
        .send(false, &operator(user), Method::GET, "/models/uploads", None)
        .await?;
    assert_eq!(list["uploads"][0]["copies"][0]["state"], "done", "{list}");
    assert_eq!(
        list["uploads"][0]["copies"][0]["sent_bytes"],
        CONFIG.len() + TOKENIZER.len() + WEIGHTS.len()
    );
    let (busy, _) = studio
        .send(
            false,
            &operator(user),
            Method::DELETE,
            &format!("/models/uploads/{upload}"),
            None,
        )
        .await?;
    assert_eq!(busy, StatusCode::NO_CONTENT);
    Ok(())
}

#[tokio::test]
async fn a_copy_waits_for_the_whole_upload() -> TestResult {
    let studio = Studio::start().await?;
    student_server(&studio);
    let user = studio.person("Ravi Kumar").await?;
    let (_, upload) = studio
        .send(
            false,
            &operator(user),
            Method::POST,
            "/models/uploads",
            Some(json!({ "folder": "tiny-llama", "files": files() })),
        )
        .await?;
    let action =
        json!({ "kind": "copy_uploaded_model", "upload": upload["id"], "tier": "student" });

    let (status, body) = studio.preview(&action).await?;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(
        body["message"]
            .to_string()
            .contains("have not fully arrived")
    );
    Ok(())
}

#[tokio::test]
async fn the_health_check_lists_what_the_tier_router_serves() -> TestResult {
    let studio = Studio::start().await?;
    studio.cluster.answer(
        Method::GET,
        "/api/v1/namespaces/reva-inference/services",
        StatusCode::OK,
        json!({ "items": [{ "metadata": { "name": "student-router-service" }, "spec": { "ports": [{ "port": 80 }] } }] }),
    );
    studio.cluster.answer(
        Method::GET,
        "/api/v1/namespaces/reva-inference/services/http:student-router-service:80/proxy/v1/models",
        StatusCode::OK,
        json!({ "data": [{ "id": "/data/models/tiny-llama" }] }),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, answers) = studio
        .send(
            false,
            &operator(user),
            Method::GET,
            "/serving/answers/student",
            None,
        )
        .await?;
    let (_, other) = studio
        .send(
            false,
            &operator(user),
            Method::GET,
            "/serving/answers/researcher",
            None,
        )
        .await?;
    let (unknown, _) = studio
        .send(
            false,
            &operator(user),
            Method::GET,
            "/serving/answers/staff",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{answers}");
    assert_eq!(answers["reached"], true);
    assert_eq!(answers["models"], json!(["/data/models/tiny-llama"]));
    assert_eq!(other["reached"], false);
    assert_eq!(unknown, StatusCode::NOT_FOUND);
    Ok(())
}

fn shared_volume(studio: &Studio) {
    studio.cluster.answer(
        Method::GET,
        "/api/v1/namespaces/reva-inference/persistentvolumeclaims/student-llm",
        StatusCode::OK,
        json!({
            "metadata": { "name": "student-llm", "labels": { "app": "vllm" } },
            "spec": { "accessModes": ["ReadOnlyMany"], "resources": { "requests": { "storage": "500Gi" } }, "storageClassName": "", "volumeName": "models-worker-2" },
        }),
    );
    studio.cluster.answer(
        Method::GET,
        "/api/v1/persistentvolumes/models-worker-2",
        StatusCode::OK,
        json!({
            "metadata": { "name": "models-worker-2" },
            "spec": { "hostPath": { "path": "/mnt/reva-data/models" }, "capacity": { "storage": "500Gi" }, "accessModes": ["ReadOnlyMany"], "claimRef": { "name": "student-llm" } },
        }),
    );
}

#[tokio::test]
async fn a_new_engine_volume_points_at_the_same_shared_folder() -> TestResult {
    let studio = Studio::start().await?;
    shared_volume(&studio);
    let action = json!({ "kind": "add_model_volume", "engine": "student-embed", "copy_from": "student-llm" });

    let (status, plan) = studio.preview(&action).await?;

    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(
        plan["after"]["volume"]["spec"]["hostPath"]["path"],
        "/mnt/reva-data/models"
    );
    assert_eq!(
        plan["after"]["volume"]["spec"]["claimRef"],
        json!({ "namespace": "reva-inference", "name": "student-embed" })
    );
    assert_eq!(
        plan["after"]["volume"]["spec"]["persistentVolumeReclaimPolicy"],
        "Retain"
    );
    assert_eq!(
        plan["after"]["claim"]["spec"]["volumeName"],
        "student-embed"
    );
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn readiness_names_what_blocks_leaving_practice_mode() -> TestResult {
    let studio = Studio::start().await?;
    student_server(&studio);
    shared_volume(&studio);
    studio.cluster.answer(
        Method::POST,
        "/apis/authorization.k8s.io/v1/selfsubjectaccessreviews",
        StatusCode::CREATED,
        json!({ "status": { "allowed": true } }),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, readiness) = studio
        .send(true, &operator(user), Method::GET, "/readiness", None)
        .await?;

    assert_eq!(status, StatusCode::OK, "{readiness}");
    assert_eq!(readiness["dry_run_only"], true);
    assert_eq!(readiness["ready_to_leave_practice"], false);
    let verdict = |id: &str| {
        readiness["findings"]
            .as_array()
            .and_then(|findings| findings.iter().find(|finding| finding["id"] == id))
            .map_or(Value::Null, |finding| finding["verdict"].clone())
    };
    assert_eq!(verdict("helper_tool"), "blocked");
    assert_eq!(verdict("rbac"), "ready");
    assert_eq!(verdict("data_dir"), "ready");
    assert_eq!(verdict("uploads"), "ready");
    assert_eq!(verdict("hf_token"), "warning");
    assert_eq!(verdict("helper_ran"), "unknown");
    Ok(())
}

#[tokio::test]
async fn readiness_asks_for_every_right_model_serving_uses() -> TestResult {
    let studio = Studio::start().await?;
    student_server(&studio);
    shared_volume(&studio);
    studio.cluster.answer(
        Method::POST,
        "/apis/authorization.k8s.io/v1/selfsubjectaccessreviews",
        StatusCode::CREATED,
        json!({ "status": { "allowed": false } }),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, readiness) = studio
        .send(true, &operator(user), Method::GET, "/readiness", None)
        .await?;

    assert_eq!(status, StatusCode::OK, "{readiness}");
    let rbac = readiness["findings"]
        .as_array()
        .and_then(|findings| findings.iter().find(|finding| finding["id"] == "rbac"))
        .map_or(Value::Null, Clone::clone);
    assert_eq!(rbac["verdict"], "blocked");
    let detail = rbac["detail"].as_str().unwrap_or_default();
    for right in [
        "get pods/log",
        "list services",
        "get persistentvolumeclaims",
        "list persistentvolumeclaims",
        "get persistentvolumes",
        "get customresourcedefinitions",
        "list vllmruntimes",
        "get cacheservers",
        "patch cacheservers",
        "delete deployments",
        "delete services",
        "delete pods",
    ] {
        assert!(detail.contains(right), "{right} missing from {detail}");
    }
    Ok(())
}

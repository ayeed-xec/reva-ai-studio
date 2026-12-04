use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::sealed::SealedSecrets;
use studio_auth::secret::{SecretSource, SecretString};
use studio_auth::user::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::support::{Studio, TestResult, administrator, operator};

pub const JOBS: &str = "/apis/batch/v1/namespaces/reva-inference/jobs";
pub const PODS: &str = "/api/v1/namespaces/reva-inference/pods";

pub fn student_server(studio: &Studio) {
    let node = json!({ "metadata": { "name": "worker-2", "labels": { "reva.miphi.ai/workload": "student" } } });
    studio.cluster.answer(
        Method::GET,
        "/api/v1/nodes/worker-2",
        StatusCode::OK,
        node.clone(),
    );
    studio.cluster.answer(
        Method::GET,
        "/api/v1/nodes",
        StatusCode::OK,
        json!({ "items": [node] }),
    );
    studio.cluster.answer(
        Method::GET,
        "/apis/production-stack.vllm.ai/v1alpha1/namespaces/reva-inference/vllmruntimes",
        StatusCode::OK,
        json!({ "items": [{
            "metadata": { "name": "student-llm" },
            "spec": {
                "model": { "modelURL": "/data/models/qwen2.5-7b" },
                "deploymentConfig": { "nodeSelector": { "reva.miphi.ai/workload": "student" } },
            },
        }] }),
    );
    let labels = json!({ "reva.studio/purpose": "folder-scan", "reva.studio/server": "worker-2" });
    studio.cluster.answer(
        Method::GET,
        JOBS,
        StatusCode::OK,
        json!({ "items": [{
            "metadata": { "name": "folder-scan-worker-2-1", "labels": labels, "creationTimestamp": "2026-11-30T09:00:00Z" },
            "status": { "succeeded": 1 },
        }] }),
    );
    studio.cluster.answer(
        Method::GET,
        PODS,
        StatusCode::OK,
        json!({ "items": [{ "metadata": { "name": "folder-scan-worker-2-1-q7x", "labels": { "job-name": "folder-scan-worker-2-1" } } }] }),
    );
    studio.cluster.answer(
        Method::GET,
        &format!("{PODS}/folder-scan-worker-2-1-q7x/log"),
        StatusCode::OK,
        json!(
            "models\t15000000\t1\tqwen2.5-7b\nmodels\t2097152\t0\tphi-3\ndatasets\t42\t0\tsquad\n"
        ),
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

#[tokio::test]
async fn lists_each_serving_server_folders_with_size_and_the_engine_using_them() -> TestResult {
    let studio = Studio::start().await?;
    student_server(&studio);
    let user = studio.person("Ravi Kumar").await?;

    let (status, files) = studio
        .send(false, &operator(user), Method::GET, "/models", None)
        .await?;

    assert_eq!(status, StatusCode::OK, "{files}");
    assert_eq!(files["data_dir"], "/mnt/reva-data");
    let server = &files["servers"][0];
    assert_eq!(server["server"], "worker-2");
    assert_eq!(server["tier"], "student");
    assert_eq!(server["scan"]["state"], "done");
    assert_eq!(server["scan"]["folders"][0]["name"], "qwen2.5-7b");
    assert_eq!(
        server["scan"]["folders"][0]["used_by"],
        json!(["student-llm"])
    );
    assert_eq!(server["scan"]["folders"][1]["used_by"], json!([]));
    assert_eq!(server["scan"]["folders"][2]["kind"], "dataset");
    Ok(())
}

#[tokio::test]
async fn a_scan_whose_log_may_not_be_read_is_marked_unreadable_not_an_error() -> TestResult {
    let studio = Studio::start().await?;
    student_server(&studio);
    studio.cluster.answer(
        Method::GET,
        &format!("{PODS}/folder-scan-worker-2-1-q7x/log"),
        StatusCode::FORBIDDEN,
        json!({ "message": "forbidden" }),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, files) = studio
        .send(false, &operator(user), Method::GET, "/models", None)
        .await?;

    assert_eq!(status, StatusCode::OK, "{files}");
    assert_eq!(files["servers"][0]["scan"]["state"], "unreadable");
    assert_eq!(files["servers"][0]["scan"]["folders"], json!([]));
    Ok(())
}

#[tokio::test]
async fn a_download_is_a_job_pinned_to_the_server_that_reads_the_token_secret_by_name() -> TestResult
{
    let studio = Studio::start().await?;
    student_server(&studio);
    let action = json!({
        "kind": "download_model",
        "server": "worker-2",
        "repository": "meta-llama/Llama-3.1-8B-Instruct",
        "folder": "llama-3.1-8b",
        "dataset": false,
        "token_secret": "hf-token",
    });

    let (status, plan) = preview(&studio, action.clone()).await?;
    let user = studio.person("Lakshmi Anand").await?;
    studio
        .cluster
        .answer(Method::POST, JOBS, StatusCode::CREATED, json!({}));
    let (applied, record) = studio
        .send(
            false,
            &administrator(user),
            Method::POST,
            "/actions/apply",
            Some(json!({ "action": action, "fingerprint": plan["fingerprint"], "reason": "New term model", "typed_name": null })),
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["risk"], "normal");
    assert!(
        plan["impact"]
            .to_string()
            .contains("The studio never reads or stores the token")
    );
    let job = &plan["after"]["spec"]["template"]["spec"];
    assert_eq!(job["nodeName"], "worker-2");
    assert_eq!(
        job["containers"][0]["envFrom"],
        json!([{ "secretRef": { "name": "hf-token" } }])
    );
    assert_eq!(job["containers"][0]["command"][0], "sh");
    assert!(
        job["containers"][0]["command"][2]
            .as_str()
            .unwrap_or_default()
            .contains("hf download \"$REPOSITORY\" --local-dir \"$PART\"")
    );
    assert!(
        job["containers"][0]["command"][2]
            .as_str()
            .unwrap_or_default()
            .contains("mv \"$PART\" \"$DEST\"")
    );
    assert_eq!(
        job["containers"][0]["env"],
        json!([
            { "name": "REPOSITORY", "value": "meta-llama/Llama-3.1-8B-Instruct" },
            { "name": "DEST", "value": "/data/models/llama-3.1-8b" },
            { "name": "KIND", "value": "model" },
        ])
    );
    assert_eq!(applied, StatusCode::OK, "{record}");
    assert_eq!(record["outcome"], "done");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].method, Method::POST);
    assert_eq!(
        writes[0].body["metadata"]["name"],
        "model-download-1796115600"
    );
    assert_eq!(
        writes[0].body["metadata"]["labels"]["reva.studio/purpose"],
        "model-download"
    );
    assert!(!writes[0].body.to_string().contains("HF_TOKEN"));
    Ok(())
}

#[tokio::test]
async fn a_saved_token_reaches_the_download_through_a_cluster_secret_only() -> TestResult {
    let studio = Studio::start().await?;
    student_server(&studio);
    let token = "hf_fixture_token_do_not_show";
    let key = std::env::temp_dir().join(format!("clusterops-key-{}", Uuid::new_v4().simple()));
    let secrets = SealedSecrets::open(studio.db.db().pool().clone(), &key).await?;
    let user = studio.person("Lakshmi Anand").await?;
    secrets
        .write(
            "huggingface.token",
            &SecretString::new(token),
            UserId::from_uuid(user.as_uuid()),
            OffsetDateTime::from_unix_timestamp(1_796_115_000)?,
        )
        .await?;
    studio
        .secrets
        .set(Arc::new(secrets))
        .map_err(|_| "the secrets were already set")?;
    let action = json!({
        "kind": "download_model",
        "server": "worker-2",
        "repository": "meta-llama/Llama-3.1-8B-Instruct",
        "folder": "llama-3.1-8b",
        "dataset": false,
        "token_secret": null,
    });
    studio.cluster.answer(
        Method::POST,
        "/api/v1/namespaces/reva-inference/secrets",
        StatusCode::CREATED,
        json!({}),
    );
    studio
        .cluster
        .answer(Method::POST, JOBS, StatusCode::CREATED, json!({}));

    let (status, plan) = preview(&studio, action.clone()).await?;
    let (applied, record) = studio
        .apply(
            &administrator(user),
            false,
            &action,
            &plan,
            "Gated model",
            None,
        )
        .await?;
    let (_, files) = studio
        .send(false, &operator(user), Method::GET, "/models", None)
        .await?;
    let history: Vec<(String,)> =
        sqlx::query_as("SELECT before::text || after::text || detail FROM clusterops_actions")
            .fetch_all(studio.db.db().pool())
            .await?;
    std::fs::remove_file(&key).ok();

    assert_eq!(status, StatusCode::OK, "{plan}");
    assert!(plan["impact"].to_string().contains("Settings, Connections"));
    assert_eq!(applied, StatusCode::OK, "{record}");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0].method, Method::POST);
    assert_eq!(
        writes[0].body["metadata"]["name"],
        "model-download-1796115600"
    );
    assert_eq!(writes[0].body["stringData"]["HF_TOKEN"], token);
    let env = &writes[1].body["spec"]["template"]["spec"]["containers"][0]["env"];
    assert_eq!(
        env[3],
        json!({ "name": "HF_TOKEN", "valueFrom": { "secretKeyRef": { "name": "model-download-1796115600", "key": "HF_TOKEN" } } })
    );
    assert!(!writes[1].body.to_string().contains(token));
    assert_eq!(files["hugging_face_token"], true);
    for text in [plan.to_string(), record.to_string(), files.to_string()]
        .iter()
        .chain(history.iter().map(|(text,)| text))
    {
        assert!(!text.contains(token), "{text}");
    }
    Ok(())
}

#[tokio::test]
async fn refuses_to_download_over_a_folder_or_to_a_server_outside_the_tiers() -> TestResult {
    let studio = Studio::start().await?;
    student_server(&studio);
    studio.cluster.answer(
        Method::GET,
        "/api/v1/nodes/cp-1",
        StatusCode::OK,
        json!({ "metadata": { "name": "cp-1", "labels": {} } }),
    );
    let download = |server: &str, folder: &str| json!({ "kind": "download_model", "server": server, "repository": "Qwen/Qwen2.5-7B-Instruct", "folder": folder, "dataset": false, "token_secret": null });

    let (there, body) = preview(&studio, download("worker-2", "phi-3")).await?;
    let (outside, _) = preview(&studio, download("cp-1", "qwen-new")).await?;
    let (bad_name, _) = preview(&studio, download("worker-2", "../etc")).await?;
    let mut other_secret = download("worker-2", "qwen-new");
    other_secret["token_secret"] = json!("model-copy-1796115600");
    let (not_hugging_face, refusal) = preview(&studio, other_secret).await?;

    assert_eq!(there, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "nothing_to_change");
    assert_eq!(outside, StatusCode::CONFLICT);
    assert_eq!(bad_name, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        not_hugging_face,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{refusal}"
    );
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn a_finished_download_removes_its_token_secret() -> TestResult {
    let studio = Studio::start().await?;
    student_server(&studio);
    let job = json!({
        "metadata": {
            "name": "model-download-1796115600",
            "labels": { "reva.studio/purpose": "model-download", "reva.studio/server": "worker-2" },
            "annotations": { "reva.studio/folder": "llama-3.1-8b" },
            "creationTimestamp": "2026-12-03T09:00:00Z",
        },
        "status": { "succeeded": 1 },
    });
    studio
        .cluster
        .answer(Method::GET, JOBS, StatusCode::OK, json!({ "items": [job] }));
    studio.cluster.answer(
        Method::DELETE,
        "/api/v1/namespaces/reva-inference/secrets/model-download-1796115600",
        StatusCode::OK,
        json!({}),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, files) = studio
        .send(false, &operator(user), Method::GET, "/models", None)
        .await?;

    assert_eq!(status, StatusCode::OK, "{files}");
    assert_eq!(files["transfers"][0]["state"], "done");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].method, Method::DELETE);
    assert_eq!(
        writes[0].path,
        "/k8s/clusters/local/api/v1/namespaces/reva-inference/secrets/model-download-1796115600"
    );
    Ok(())
}

#[tokio::test]
async fn removing_a_folder_is_high_risk_and_refused_while_an_engine_uses_it() -> TestResult {
    let studio = Studio::start().await?;
    student_server(&studio);
    let remove = |folder: &str| json!({ "kind": "remove_model_folder", "server": "worker-2", "folder": folder, "dataset": false });

    let (in_use, body) = preview(&studio, remove("qwen2.5-7b")).await?;
    let (status, plan) = preview(&studio, remove("phi-3")).await?;

    assert_eq!(in_use, StatusCode::CONFLICT);
    assert_eq!(body["code"], "not_allowed");
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("in use by student-llm"),
        "{body}"
    );
    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["risk"], "high");
    assert_eq!(plan["confirm_by_typing"], "phi-3");
    assert!(plan["impact"].to_string().contains("Frees about 2 GB"));
    assert_eq!(
        plan["after"]["spec"]["template"]["spec"]["containers"][0]["command"],
        json!(["rm", "-rf", "--", "/data/models/phi-3"])
    );
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

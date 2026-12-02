use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::support::{Studio, TestResult, administrator, operator};

const JOBS: &str = "/apis/batch/v1/namespaces/reva-inference/jobs";
const PODS: &str = "/api/v1/namespaces/reva-inference/pods";
const VOLUME: &str = "/apis/longhorn.io/v1beta2/namespaces/longhorn-system/volumes/pvc-models";

fn student_server(studio: &Studio) {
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
    studio.cluster.answer(
        Method::PATCH,
        &format!("{JOBS}/model-download-1796115600"),
        StatusCode::OK,
        json!({}),
    );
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
    assert_eq!(
        job["containers"][0]["command"],
        json!([
            "hf",
            "download",
            "meta-llama/Llama-3.1-8B-Instruct",
            "--local-dir",
            "/data/models/llama-3.1-8b"
        ])
    );
    assert_eq!(applied, StatusCode::OK, "{record}");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(
        writes[0].body["metadata"]["labels"]["reva.studio/purpose"],
        "model-download"
    );
    assert!(!writes[0].body.to_string().contains("HF_TOKEN"));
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

    assert_eq!(there, StatusCode::CONFLICT, "{body}");
    assert_eq!(outside, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad_name, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(studio.cluster.writes().len(), 0);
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
    assert_eq!(body["code"], "in_use");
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

#[tokio::test]
async fn takes_a_snapshot_of_an_attached_volume_and_refuses_a_detached_one() -> TestResult {
    let studio = Studio::start().await?;
    let volume = |state: &str| {
        json!({
            "metadata": { "name": "pvc-models", "namespace": "longhorn-system" },
            "spec": { "size": "214748364800" },
            "status": {
                "state": state,
                "robustness": "healthy",
                "kubernetesStatus": { "pvcName": "student-llm", "namespace": "reva-inference", "workloadsStatus": [{ "podName": "student-llm-5d9f7-x2k9q" }] },
            },
        })
    };
    studio
        .cluster
        .answer(Method::GET, VOLUME, StatusCode::OK, volume("detached"));
    let action = json!({ "kind": "snapshot_volume", "namespace": "longhorn-system", "volume": "pvc-models" });
    let (detached, _) = preview(&studio, action.clone()).await?;
    studio
        .cluster
        .answer(Method::GET, VOLUME, StatusCode::OK, volume("attached"));
    studio.cluster.answer(
        Method::GET,
        "/apis/longhorn.io/v1beta2/volumes",
        StatusCode::OK,
        json!({ "items": [volume("attached")] }),
    );
    studio.cluster.answer(
        Method::GET,
        "/apis/longhorn.io/v1beta2/snapshots",
        StatusCode::OK,
        json!({ "items": [] }),
    );

    let (status, plan) = preview(&studio, action.clone()).await?;
    let user = studio.person("Ravi Kumar").await?;
    let (_, listed) = studio
        .send(false, &operator(user), Method::GET, "/backup", None)
        .await?;
    let user = studio.person("Ravi Kumar").await?;
    let (dry, record) = studio
        .send(
            true,
            &operator(user),
            Method::POST,
            "/actions/apply",
            Some(json!({ "action": action, "fingerprint": plan["fingerprint"], "reason": "Before the model switch", "typed_name": null })),
        )
        .await?;

    assert_eq!(detached, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["risk"], "normal");
    assert_eq!(
        plan["after"]["spec"],
        json!({ "volume": "pvc-models", "createSnapshot": true })
    );
    assert_eq!(listed["volumes"][0]["claim"], "reva-inference/student-llm");
    assert_eq!(listed["volumes"][0]["size_gb"], 200);
    assert_eq!(dry, StatusCode::OK, "{record}");
    assert_eq!(record["outcome"], "dry_run");
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

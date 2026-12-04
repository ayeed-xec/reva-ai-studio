mod actions;
pub(crate) mod check;
pub(crate) mod copy;
mod store;
pub(crate) mod transfers;
pub(crate) mod uploads;

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use serde_json::Value;
use studio_cluster::kubernetes::{ClusterError, Kind};

pub(crate) use actions::{copy_upload, download, remove, scan};
pub(crate) use transfers::Transfer;

use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::objects::{Node, Pod};
use crate::serving::{self, engine};

const GPU_MEMORY_LABEL: &str = "nvidia.com/gpu.memory";
const MIB: u64 = 1_048_576;
const DEFAULT_GPU_PERCENT: u8 = 90;
const GIB: u64 = 1_073_741_824;
const FOLDER: &str = "reva.studio/folder";
const PURPOSE: &str = "reva.studio/purpose";
const SERVER: &str = "reva.studio/server";
const SCAN: &str = "folder-scan";
const JOB_NAME: &str = "job-name";
const SCAN_LOG_LINES: u32 = 20_000;
pub(crate) const HF_TOKEN_NAME: &str = "huggingface.token";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FolderKind {
    Model,
    Dataset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ScanState {
    Running,
    Done,
    Failed,
    Unreadable,
}

#[derive(Debug, Serialize)]
pub(crate) struct Folder {
    kind: FolderKind,
    name: String,
    size_kb: u64,
    tool_template: bool,
    used_by: Vec<String>,
    check: Option<check::ModelCheck>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Scan {
    at: String,
    state: ScanState,
    folders: Vec<Folder>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ServerFiles {
    server: String,
    tier: String,
    scan: Option<Scan>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ModelFiles {
    data_dir: String,
    servers: Vec<ServerFiles>,
    transfers: Vec<Transfer>,
    uploads_enabled: bool,
    hugging_face_token: bool,
    gpu_memory_gib: u32,
}

pub(crate) async fn files(
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<ModelFiles>, ConsoleFailure> {
    let servers: Vec<Node> = console.cluster.list(Kind::NODES, None, &[]).await?;
    let runtimes = runtimes(&console).await?;
    let mut listed = Vec::new();
    for server in &servers {
        if let Some(tier) = tier_of_server(&console, server) {
            listed.push(ServerFiles {
                scan: latest_scan(&console, &server.metadata.name, tier, &runtimes).await?,
                server: server.metadata.name.clone(),
                tier: tier.to_owned(),
            });
        }
    }
    Ok(Json(ModelFiles {
        data_dir: console.serving.data_dir.clone(),
        servers: listed,
        transfers: transfers::recent(&console).await?,
        uploads_enabled: console.serving.upload_dir.is_some(),
        hugging_face_token: hugging_face_token(&console).await,
        gpu_memory_gib: console.serving.gpu_memory_gib,
    }))
}

pub(crate) async fn hugging_face_token(console: &Console) -> bool {
    match &console.secrets {
        Some(secrets) => matches!(secrets.stamp(HF_TOKEN_NAME).await, Ok(Some(_))),
        None => false,
    }
}

pub(crate) async fn folder_check(
    console: &Console,
    tier: &str,
    folder: &str,
) -> Result<Option<check::ModelCheck>, ConsoleFailure> {
    let servers: Vec<Node> = console.cluster.list(Kind::NODES, None, &[]).await?;
    for server in servers
        .iter()
        .filter(|server| tier_of_server(console, server) == Some(tier))
    {
        if let Some(scan) = latest_scan(console, &server.metadata.name, tier, &[]).await?
            && let Some(found) = find(Some(&scan), FolderKind::Model, folder)
        {
            return Ok(found.check.clone());
        }
    }
    Ok(None)
}

pub(crate) async fn serving_notes(
    console: &Console,
    tier: &str,
    model_url: &str,
    runtime: &Value,
    gpu_memory_percent: Option<u8>,
) -> Result<Vec<String>, ConsoleFailure> {
    let folder = last_part(model_url);
    let Some(check) = folder_check(console, tier, folder).await? else {
        return Ok(Vec::new());
    };
    let mut notes = Vec::new();
    if check.embedding {
        notes.push(format!(
            "{folder} is an embedding model: it turns text into numbers for search and does not chat. The engine is marked as an embedding engine."
        ));
    }
    notes.extend(
        check
            .problems
            .iter()
            .map(|problem| format!("At the last folder check, {folder} had a problem: {problem}")),
    );
    let percent = gpu_memory_percent
        .or_else(|| engine::gpu_share(runtime))
        .unwrap_or(DEFAULT_GPU_PERCENT);
    let gpus = runtime["spec"]["vllmConfig"]["tensorParallelSize"]
        .as_u64()
        .unwrap_or(1);
    notes.extend(check::fit_warning(
        &check,
        folder,
        gpu_bytes(console, tier).await?,
        percent,
        gpus,
    ));
    Ok(notes)
}

pub(crate) async fn is_embedding(
    console: &Console,
    tier: &str,
    model_url: &str,
) -> Result<bool, ConsoleFailure> {
    Ok(folder_check(console, tier, last_part(model_url))
        .await?
        .is_some_and(|check| check.embedding))
}

pub(crate) async fn gpu_bytes(console: &Console, tier: &str) -> Result<u64, ConsoleFailure> {
    let servers: Vec<Node> = console.cluster.list(Kind::NODES, None, &[]).await?;
    let labelled = servers
        .iter()
        .filter(|server| tier_of_server(console, server) == Some(tier))
        .filter_map(|server| server.metadata.labels.get(GPU_MEMORY_LABEL))
        .filter_map(|mebibytes| mebibytes.parse::<u64>().ok())
        .min();
    Ok(labelled.map_or_else(
        || u64::from(console.serving.gpu_memory_gib).saturating_mul(GIB),
        |mebibytes| mebibytes.saturating_mul(MIB),
    ))
}

pub(crate) async fn missing_on_tier(
    console: &Console,
    tier: &str,
    model_url: &str,
) -> Result<Vec<String>, ConsoleFailure> {
    let folder = last_part(model_url);
    let servers: Vec<Node> = console.cluster.list(Kind::NODES, None, &[]).await?;
    let mut lines = Vec::new();
    for server in servers
        .iter()
        .filter(|server| tier_of_server(console, server) == Some(tier))
    {
        let name = &server.metadata.name;
        match latest_scan(console, name, tier, &[]).await? {
            Some(scan) if scan.state == ScanState::Done => {
                if find(Some(&scan), FolderKind::Model, folder).is_none() {
                    lines.push(format!(
                        "{folder} was not on {name} at the last folder check. If the engine loads it from disk, download it first on the Model files page."
                    ));
                }
            }
            Some(scan) if scan.state == ScanState::Unreadable => lines.push(format!(
                "The last folder check on {name} could not be read (the studio may not get pods/log), so the console cannot tell whether {folder} is there."
            )),
            _ => lines.push(format!(
                "The folders on {name} have not been checked yet, so the console cannot tell whether {folder} is there."
            )),
        }
    }
    Ok(lines)
}

fn last_part(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
}

async fn runtimes(console: &Console) -> Result<Vec<Value>, ConsoleFailure> {
    Ok(console
        .cluster
        .list(Kind::VLLM_RUNTIMES, Some(serving::NAMESPACE), &[])
        .await?)
}

fn tier_of_server<'a>(console: &Console, server: &'a Node) -> Option<&'a str> {
    server
        .metadata
        .labels
        .get(&console.pool_label)
        .map(String::as_str)
        .filter(|tier| console.serving.tiers.iter().any(|known| known == tier))
}

async fn latest_scan(
    console: &Console,
    server: &str,
    tier: &str,
    runtimes: &[Value],
) -> Result<Option<Scan>, ConsoleFailure> {
    let selector = format!("{PURPOSE}={SCAN},{SERVER}={server}");
    let jobs: Vec<Value> = console
        .cluster
        .list(
            Kind::JOBS,
            Some(serving::NAMESPACE),
            &[("labelSelector", selector.as_str())],
        )
        .await?;
    let Some(latest) = jobs
        .iter()
        .filter(|job| {
            let labels = &job["metadata"]["labels"];
            labels[PURPOSE] == SCAN && labels[SERVER] == server
        })
        .max_by_key(|job| {
            job["metadata"]["creationTimestamp"]
                .as_str()
                .unwrap_or_default()
        })
    else {
        return Ok(None);
    };
    let status = &latest["status"];
    let state = if status["succeeded"].as_u64().unwrap_or(0) > 0 {
        ScanState::Done
    } else if status["failed"].as_u64().unwrap_or(0) > 0 {
        ScanState::Failed
    } else {
        ScanState::Running
    };
    let (state, folders) = if state == ScanState::Done {
        let job = latest["metadata"]["name"].as_str().unwrap_or_default();
        match scan_log(console, job).await? {
            Some(log) => (state, parse(&log, tier, runtimes, &console.pool_label)),
            None => (ScanState::Unreadable, Vec::new()),
        }
    } else {
        (state, Vec::new())
    };
    Ok(Some(Scan {
        at: latest["metadata"]["creationTimestamp"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        state,
        folders,
    }))
}

pub(crate) async fn readable_log(
    console: &Console,
    pod: &str,
    lines: u32,
) -> Result<Option<String>, ClusterError> {
    match console
        .cluster
        .logs(serving::NAMESPACE, pod, None, lines)
        .await
    {
        Ok(log) => Ok(Some(log.unwrap_or_default())),
        Err(ClusterError::Forbidden(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

async fn scan_log(console: &Console, job: &str) -> Result<Option<String>, ConsoleFailure> {
    let selector = format!("{JOB_NAME}={job}");
    let pods: Vec<Pod> = console
        .cluster
        .list(
            Kind::PODS,
            Some(serving::NAMESPACE),
            &[("labelSelector", selector.as_str())],
        )
        .await?;
    let Some(pod) = pods
        .iter()
        .find(|pod| pod.metadata.labels.get(JOB_NAME).map(String::as_str) == Some(job))
    else {
        return Ok(Some(String::new()));
    };
    Ok(readable_log(console, &pod.metadata.name, SCAN_LOG_LINES).await?)
}

fn parse(log: &str, tier: &str, runtimes: &[Value], pool_label: &str) -> Vec<Folder> {
    let mut files: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut configs: BTreeMap<&str, Value> = BTreeMap::new();
    for line in log.lines() {
        let mut fields = line.splitn(3, '\t');
        match (fields.next(), fields.next(), fields.next()) {
            (Some("file"), Some(folder), Some(file)) => {
                files.entry(folder).or_default().push(file);
            }
            (Some("config"), Some(folder), Some(text)) => {
                if let Ok(config) = serde_json::from_str(text) {
                    configs.insert(folder, config);
                }
            }
            _ => {}
        }
    }
    log.lines()
        .filter_map(|line| {
            let mut fields = line.splitn(4, '\t');
            let kind = match fields.next()? {
                "models" => FolderKind::Model,
                "datasets" => FolderKind::Dataset,
                _ => return None,
            };
            let size_kb: u64 = fields.next()?.parse().ok()?;
            let tool_template = fields.next()? == "1";
            let name = fields.next()?.to_owned();
            let (used_by, check) = if kind == FolderKind::Model {
                let used_by = runtimes
                    .iter()
                    .filter(|runtime| engine::tier_of(&runtime["spec"], pool_label) == Some(tier))
                    .filter(|runtime| {
                        runtime["spec"]["model"]["modelURL"].as_str().map(last_part)
                            == Some(name.as_str())
                    })
                    .map(|runtime| engine::name(runtime).to_owned())
                    .collect();
                let listed = files.get(name.as_str());
                let check = listed.map(|listed| {
                    check::inspect(&check::Contents {
                        config: configs.get(name.as_str()),
                        files: listed.clone(),
                        size_bytes: size_kb.saturating_mul(1024),
                    })
                });
                (used_by, check)
            } else {
                (Vec::new(), None)
            };
            Some(Folder {
                kind,
                name,
                size_kb,
                tool_template,
                used_by,
                check,
            })
        })
        .collect()
}

fn find<'a>(scan: Option<&'a Scan>, kind: FolderKind, name: &str) -> Option<&'a Folder> {
    scan?
        .folders
        .iter()
        .find(|folder| folder.kind == kind && folder.name == name)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_the_folder_list_and_which_engine_of_the_tier_uses_each_model() {
        let runtimes = [
            json!({ "metadata": { "name": "student-llm" }, "spec": {
                "model": { "modelURL": "/data/models/qwen2.5-7b/" },
                "deploymentConfig": { "nodeSelector": { "reva.miphi.ai/workload": "student" } },
            } }),
            json!({ "metadata": { "name": "researcher-llm" }, "spec": {
                "model": { "modelURL": "/data/models/qwen2.5-7b" },
                "deploymentConfig": { "nodeSelector": { "reva.miphi.ai/workload": "researcher" } },
            } }),
        ];
        let log = "models\t15000000\t1\tqwen2.5-7b\nmodels\t900\t0\tphi-3\ndatasets\t42\t0\tsquad\nnoise\n";

        let folders = parse(log, "student", &runtimes, "reva.miphi.ai/workload");

        assert_eq!(folders.len(), 3);
        assert_eq!(
            folders.first().map(|folder| folder.used_by.clone()),
            Some(vec!["student-llm".to_owned()])
        );
        assert_eq!(
            folders.first().map(|folder| folder.tool_template),
            Some(true)
        );
        assert_eq!(folders.get(1).map(|folder| folder.used_by.len()), Some(0));
        assert_eq!(
            folders.get(2).map(|folder| folder.kind),
            Some(FolderKind::Dataset)
        );
    }
}

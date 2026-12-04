mod actions;

use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use serde_json::Value;
use studio_cluster::kubernetes::Kind;

pub(crate) use actions::{download, remove, scan};

use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::objects::{Node, Pod};
use crate::serving::{self, engine};

const PURPOSE: &str = "reva.studio/purpose";
const SERVER: &str = "reva.studio/server";
const SCAN: &str = "folder-scan";
const JOB_NAME: &str = "job-name";
const SCAN_LOG_LINES: u32 = 5000;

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
}

#[derive(Debug, Serialize)]
pub(crate) struct Folder {
    kind: FolderKind,
    name: String,
    size_kb: u64,
    tool_template: bool,
    used_by: Vec<String>,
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
    }))
}

pub(crate) async fn last_checks(
    console: &Console,
) -> Result<Vec<(String, Option<ScanState>)>, ConsoleFailure> {
    let servers: Vec<Node> = console.cluster.list(Kind::NODES, None, &[]).await?;
    let mut states = Vec::new();
    for server in &servers {
        if let Some(tier) = tier_of_server(console, server) {
            let scan = latest_scan(console, &server.metadata.name, tier, &[]).await?;
            states.push((server.metadata.name.clone(), scan.map(|scan| scan.state)));
        }
    }
    Ok(states)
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
    let folders = if state == ScanState::Done {
        let job = latest["metadata"]["name"].as_str().unwrap_or_default();
        parse(
            &scan_log(console, job).await?,
            tier,
            runtimes,
            &console.pool_label,
        )
    } else {
        Vec::new()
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

async fn scan_log(console: &Console, job: &str) -> Result<String, ConsoleFailure> {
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
        return Ok(String::new());
    };
    Ok(console
        .cluster
        .logs(serving::NAMESPACE, &pod.metadata.name, None, SCAN_LOG_LINES)
        .await?
        .unwrap_or_default())
}

fn parse(log: &str, tier: &str, runtimes: &[Value], pool_label: &str) -> Vec<Folder> {
    log.lines()
        .filter_map(|line| {
            let mut fields = line.splitn(4, '\t');
            let kind = match fields.next()? {
                "models" => FolderKind::Model,
                "datasets" => FolderKind::Dataset,
                _ => return None,
            };
            let size_kb = fields.next()?.parse().ok()?;
            let tool_template = fields.next()? == "1";
            let name = fields.next()?.to_owned();
            let used_by = if kind == FolderKind::Model {
                runtimes
                    .iter()
                    .filter(|runtime| engine::tier_of(&runtime["spec"], pool_label) == Some(tier))
                    .filter(|runtime| {
                        runtime["spec"]["model"]["modelURL"].as_str().map(last_part)
                            == Some(name.as_str())
                    })
                    .map(|runtime| engine::name(runtime).to_owned())
                    .collect()
            } else {
                Vec::new()
            };
            Some(Folder {
                kind,
                name,
                size_kb,
                tool_template,
                used_by,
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

use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use serde_json::{Value, json};
use studio_cluster::kubernetes::Kind;
use time::OffsetDateTime;

use crate::actions::{Draft, Refusal, Target, Work};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::nodes;
use crate::objects::{Node, Pod};
use crate::serving::engine;

const PURPOSE: &str = "reva.studio/purpose";
const SERVER: &str = "reva.studio/server";
const SCAN: &str = "folder-scan";
const JOB_NAME: &str = "job-name";
const KEEP_FINISHED_SECONDS: u32 = 604_800;
const SCAN_LOG_LINES: u32 = 5000;
const LONGEST_FOLDER: usize = 128;
const LONGEST_REPOSITORY_PART: usize = 96;
const SCAN_SCRIPT: &str = "cd /data || exit 1\nfor kind in models datasets; do\n  [ -d \"$kind\" ] || continue\n  for dir in \"$kind\"/*/; do\n    [ -d \"$dir\" ] || continue\n    name=$(basename \"$dir\")\n    size=$(du -sk \"$dir\" | cut -f1)\n    tools=0\n    if grep -qs -e '\"tools\"' -e 'tool_call' \"$dir\"tokenizer_config.json \"$dir\"chat_template*; then tools=1; fi\n    printf '%s\\t%s\\t%s\\t%s\\n' \"$kind\" \"$size\" \"$tools\" \"$name\"\n  done\ndone\n";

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

pub(crate) async fn scan(
    console: &Console,
    server: &str,
    now: OffsetDateTime,
) -> Result<Draft, ConsoleFailure> {
    serving_server(console, server).await?;
    let name = format!("{SCAN}-{server}-{}", now.unix_timestamp());
    Ok(Draft {
        summary: format!("Check the model and dataset folders on {server}"),
        impact: vec![
            format!(
                "A small helper program starts on {server}, reads the folder sizes under {} and stops. Nothing is changed.",
                console.serving.data_dir
            ),
            "The list on this page updates when it finishes, usually within a minute.".to_owned(),
        ],
        before: json!({ "server": server }),
        patch: helper(
            console,
            &name,
            server,
            SCAN,
            &["sh", "-c", SCAN_SCRIPT],
            true,
            None,
        ),
        evict: Vec::new(),
        target: job(console, name),
        work: Work::Create,
    })
}

pub(crate) async fn download(
    console: &Console,
    server: &str,
    repository: &str,
    folder: &str,
    dataset: bool,
    token_secret: Option<&str>,
    now: OffsetDateTime,
) -> Result<Draft, ConsoleFailure> {
    if !valid_repository(repository) {
        return Err(Refusal::NotAllowed(format!(
            "`{repository}` is not a Hugging Face name. Copy it from the model's page, such as Qwen/Qwen2.5-7B-Instruct."
        ))
        .into());
    }
    if !valid_folder(folder) {
        return Err(not_a_folder(folder).into());
    }
    if token_secret.is_some_and(|secret| !valid_object_name(secret)) {
        return Err(Refusal::NotAllowed(
            "Give the name of the cluster secret that holds the Hugging Face token, such as hf-token, or leave it empty for a public model.".to_owned(),
        )
        .into());
    }
    let tier = serving_server(console, server).await?;
    let kind = kind_of(dataset);
    let runtimes = runtimes(console).await?;
    let scan = latest_scan(console, server, &tier, &runtimes).await?;
    if find(scan.as_ref(), kind, folder).is_some() {
        return Err(Refusal::NothingToChange(format!(
            "{folder} is already on {server}. Pick another folder name, or remove the old folder first."
        ))
        .into());
    }
    let path = format!("/data/{}/{folder}", subfolder(kind));
    let mut command = vec!["hf", "download", repository, "--local-dir", path.as_str()];
    if dataset {
        command.extend(["--repo-type", "dataset"]);
    }
    let name = format!("model-download-{}", now.unix_timestamp());
    Ok(Draft {
        summary: format!("Download {repository} to {server}"),
        impact: vec![
            format!(
                "A helper program on {server} downloads {repository} from Hugging Face into {}.",
                host_path(console, kind, folder)
            ),
            "Large models take an hour or more. The download goes on if you close this page; press Check folder sizes later to see it.".to_owned(),
            match token_secret {
                Some(secret) => format!(
                    "It signs in with the token kept in the cluster secret {secret}. The studio never reads or stores the token."
                ),
                None => "It downloads without signing in, which works only for public models.".to_owned(),
            },
        ],
        before: json!({ "server": server, "folder": host_path(console, kind, folder), "there": false }),
        patch: helper(console, &name, server, "model-download", &command, false, token_secret),
        evict: Vec::new(),
        target: job(console, name),
        work: Work::Create,
    })
}

pub(crate) async fn remove(
    console: &Console,
    server: &str,
    folder: &str,
    dataset: bool,
    now: OffsetDateTime,
) -> Result<Draft, ConsoleFailure> {
    if !valid_folder(folder) {
        return Err(not_a_folder(folder).into());
    }
    let tier = serving_server(console, server).await?;
    let kind = kind_of(dataset);
    let runtimes = runtimes(console).await?;
    let scan = latest_scan(console, server, &tier, &runtimes).await?;
    let found = find(scan.as_ref(), kind, folder).ok_or_else(|| {
        ConsoleFailure::Missing(format!(
            "{folder} was not on {server} at the last folder check. Press Check folder sizes, then pick the folder from the list."
        ))
    })?;
    if !found.used_by.is_empty() {
        return Err(Refusal::InUse(format!(
            "{folder} is in use by {}. Switch those engines to another model or remove them first; an engine whose files are gone fails at its next restart.",
            found.used_by.join(", ")
        ))
        .into());
    }
    let name = format!("model-remove-{}", now.unix_timestamp());
    let path = format!("/data/{}/{folder}", subfolder(kind));
    Ok(Draft {
        summary: format!("Delete the folder {folder} on {server}"),
        impact: vec![
            format!(
                "Deletes {} on {server} for good. It cannot be undone.",
                host_path(console, kind, folder)
            ),
            format!("Frees about {} GB.", found.size_kb / 1_048_576),
            "No engine uses it, so nobody's chat stops.".to_owned(),
        ],
        before: json!({
            "server": server,
            "folder": host_path(console, kind, folder),
            "size_kb": found.size_kb,
            "used_by": found.used_by,
        }),
        patch: helper(
            console,
            &name,
            server,
            "model-remove",
            &["rm", "-rf", "--", path.as_str()],
            false,
            None,
        ),
        evict: Vec::new(),
        target: job(console, name),
        work: Work::Create,
    })
}

pub(crate) async fn missing_on_tier(
    console: &Console,
    tier: &str,
    model_url: &str,
) -> Result<Vec<String>, ConsoleFailure> {
    let folder = model_url
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(model_url);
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

async fn runtimes(console: &Console) -> Result<Vec<Value>, ConsoleFailure> {
    Ok(console
        .cluster
        .list(Kind::VLLM_RUNTIMES, Some(&console.serving.namespace), &[])
        .await?)
}

async fn serving_server(console: &Console, server: &str) -> Result<String, ConsoleFailure> {
    let node = nodes::node(console, server).await?;
    tier_of_server(console, &node)
        .map(str::to_owned)
        .ok_or_else(|| {
            Refusal::NotAllowed(format!(
                "{server} is not a server of a serving tier ({}), so it keeps no shared model files.",
                console.serving.tiers.join(", ")
            ))
            .into()
        })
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
    let namespace = console.serving.namespace.as_str();
    let selector = format!("{PURPOSE}={SCAN},{SERVER}={server}");
    let jobs: Vec<Value> = console
        .cluster
        .list(
            Kind::JOBS,
            Some(namespace),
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
    let mut folders = Vec::new();
    if state == ScanState::Done {
        let job = latest["metadata"]["name"].as_str().unwrap_or_default();
        let selector = format!("{JOB_NAME}={job}");
        let pods: Vec<Pod> = console
            .cluster
            .list(
                Kind::PODS,
                Some(namespace),
                &[("labelSelector", selector.as_str())],
            )
            .await?;
        if let Some(pod) = pods
            .iter()
            .find(|pod| pod.metadata.labels.get(JOB_NAME).map(String::as_str) == Some(job))
        {
            let log = console
                .cluster
                .logs(namespace, &pod.metadata.name, None, SCAN_LOG_LINES)
                .await?
                .unwrap_or_default();
            folders = parse(&log, tier, runtimes, &console.pool_label);
        }
    }
    Ok(Some(Scan {
        at: latest["metadata"]["creationTimestamp"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        state,
        folders,
    }))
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
                        runtime["spec"]["model"]["modelURL"]
                            .as_str()
                            .and_then(|url| url.trim_end_matches('/').rsplit('/').next())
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

fn kind_of(dataset: bool) -> FolderKind {
    if dataset {
        FolderKind::Dataset
    } else {
        FolderKind::Model
    }
}

fn subfolder(kind: FolderKind) -> &'static str {
    match kind {
        FolderKind::Model => "models",
        FolderKind::Dataset => "datasets",
    }
}

fn host_path(console: &Console, kind: FolderKind, folder: &str) -> String {
    format!(
        "{}/{}/{folder}",
        console.serving.data_dir.trim_end_matches('/'),
        subfolder(kind)
    )
}

fn job(console: &Console, name: String) -> Target {
    Target {
        kind: Some(Kind::JOBS),
        namespace: Some(console.serving.namespace.clone()),
        name,
    }
}

fn helper(
    console: &Console,
    name: &str,
    server: &str,
    purpose: &str,
    command: &[&str],
    read_only: bool,
    token_secret: Option<&str>,
) -> Value {
    let mut container = json!({
        "name": "files",
        "image": console.serving.helper_image,
        "command": command,
        "volumeMounts": [{ "name": "data", "mountPath": "/data", "readOnly": read_only }],
    });
    if let Some(secret) = token_secret {
        container["envFrom"] = json!([{ "secretRef": { "name": secret } }]);
    }
    let labels = json!({ PURPOSE: purpose, SERVER: server });
    json!({
        "apiVersion": "batch/v1",
        "kind": "Job",
        "metadata": { "name": name, "namespace": console.serving.namespace, "labels": labels },
        "spec": {
            "backoffLimit": 0,
            "ttlSecondsAfterFinished": KEEP_FINISHED_SECONDS,
            "template": {
                "metadata": { "labels": labels },
                "spec": {
                    "nodeName": server,
                    "restartPolicy": "Never",
                    "containers": [container],
                    "volumes": [{
                        "name": "data",
                        "hostPath": { "path": console.serving.data_dir, "type": "Directory" },
                    }],
                },
            },
        },
    })
}

fn not_a_folder(folder: &str) -> Refusal {
    Refusal::NotAllowed(format!(
        "`{folder}` is not a folder name. Use letters, digits, `.`, `_` and `-`, such as Qwen2.5-7B-Instruct."
    ))
}

fn valid_folder(name: &str) -> bool {
    name.len() <= LONGEST_FOLDER && plain_name(name)
}

fn valid_repository(name: &str) -> bool {
    name.split_once('/').is_some_and(|(owner, model)| {
        [owner, model]
            .iter()
            .all(|part| part.len() <= LONGEST_REPOSITORY_PART && plain_name(part))
    })
}

fn plain_name(name: &str) -> bool {
    name.bytes()
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        && !name.contains("..")
}

fn valid_object_name(name: &str) -> bool {
    name.len() <= 253
        && name
            .bytes()
            .next()
            .is_some_and(|first| first.is_ascii_alphanumeric())
        && name
            .bytes()
            .last()
            .is_some_and(|last| last.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-.".contains(&byte))
}

#[cfg(test)]
mod tests {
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

    #[test]
    fn accepts_only_plain_folder_and_model_names() {
        assert!(valid_folder("Qwen2.5-7B-Instruct"));
        assert!(!valid_folder("../etc"));
        assert!(!valid_folder("a/b"));
        assert!(!valid_folder(".hidden"));
        assert!(valid_repository("Qwen/Qwen2.5-7B-Instruct"));
        assert!(!valid_repository("Qwen"));
        assert!(!valid_repository("a/b/c"));
        assert!(!valid_repository("a/$(reboot)"));
        assert!(valid_object_name("hf-token"));
        assert!(!valid_object_name("HF_TOKEN"));
    }
}

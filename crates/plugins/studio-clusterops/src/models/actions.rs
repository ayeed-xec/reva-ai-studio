use serde_json::{Value, json};
use studio_cluster::kubernetes::Kind;
use time::OffsetDateTime;

use super::{FolderKind, PURPOSE, SCAN, SERVER, find, latest_scan, runtimes, tier_of_server};
use crate::actions::{Call, Draft, Refusal};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::nodes;
use crate::serving;

const KEEP_FINISHED_SECONDS: u32 = 604_800;
const LONGEST_FOLDER: usize = 128;
const LONGEST_REPOSITORY_PART: usize = 96;
const SCAN_SCRIPT: &str = "cd /data || exit 1\nfor kind in models datasets; do\n  [ -d \"$kind\" ] || continue\n  for dir in \"$kind\"/*/; do\n    [ -d \"$dir\" ] || continue\n    name=$(basename \"$dir\")\n    size=$(du -sk \"$dir\" | cut -f1)\n    tools=0\n    if grep -qs -e '\"tools\"' -e 'tool_call' \"$dir\"tokenizer_config.json \"$dir\"chat_template*; then tools=1; fi\n    printf '%s\\t%s\\t%s\\t%s\\n' \"$kind\" \"$size\" \"$tools\" \"$name\"\n  done\ndone\n";

struct Helper<'a> {
    name: String,
    server: &'a str,
    purpose: &'a str,
    command: &'a [&'a str],
    read_only: bool,
    token_secret: Option<&'a str>,
}

pub(crate) async fn scan(
    console: &Console,
    server: &str,
    now: OffsetDateTime,
) -> Result<Draft, ConsoleFailure> {
    serving_server(console, server).await?;
    let job = helper(
        console,
        &Helper {
            name: format!("{SCAN}-{server}-{}", now.unix_timestamp()),
            server,
            purpose: SCAN,
            command: &["sh", "-c", SCAN_SCRIPT],
            read_only: true,
            token_secret: None,
        },
    );
    Ok(started(
        format!("Check the model and dataset folders on {server}"),
        vec![
            format!(
                "A small helper program starts on {server}, reads the folder sizes under {} and stops. Nothing is changed.",
                console.serving.data_dir
            ),
            "The list on this page updates when it finishes, usually within a minute.".to_owned(),
        ],
        json!({ "server": server }),
        job,
    ))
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
        return Err(Refusal::Invalid(format!(
            "`{repository}` is not a Hugging Face name. Copy it from the model's page, such as Qwen/Qwen2.5-7B-Instruct."
        ))
        .into());
    }
    if !valid_folder(folder) {
        return Err(not_a_folder(folder).into());
    }
    if token_secret.is_some_and(|secret| !valid_object_name(secret)) {
        return Err(Refusal::Invalid(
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
    let job = helper(
        console,
        &Helper {
            name: format!("model-download-{}", now.unix_timestamp()),
            server,
            purpose: "model-download",
            command: &command,
            read_only: false,
            token_secret,
        },
    );
    Ok(started(
        format!("Download {repository} to {server}"),
        vec![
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
        json!({ "server": server, "folder": host_path(console, kind, folder), "there": false }),
        job,
    ))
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
        return Err(Refusal::NotAllowed(format!(
            "{folder} is in use by {}. Switch those engines to another model or remove them first; an engine whose files are gone fails at its next restart.",
            found.used_by.join(", ")
        ))
        .into());
    }
    let path = format!("/data/{}/{folder}", subfolder(kind));
    let job = helper(
        console,
        &Helper {
            name: format!("model-remove-{}", now.unix_timestamp()),
            server,
            purpose: "model-remove",
            command: &["rm", "-rf", "--", path.as_str()],
            read_only: false,
            token_secret: None,
        },
    );
    Ok(started(
        format!("Delete the folder {folder} on {server}"),
        vec![
            format!(
                "Deletes {} on {server} for good. It cannot be undone.",
                host_path(console, kind, folder)
            ),
            format!("Frees about {} GB.", found.size_kb / 1_048_576),
            "No engine uses it, so nobody's chat stops.".to_owned(),
        ],
        json!({
            "server": server,
            "folder": host_path(console, kind, folder),
            "size_kb": found.size_kb,
            "used_by": found.used_by,
        }),
        job,
    ))
}

fn started(summary: String, impact: Vec<String>, before: Value, job: Value) -> Draft {
    Draft::guarded(
        summary,
        impact,
        before,
        job.clone(),
        vec![Call::Create {
            kind: Kind::JOBS,
            namespace: Some(serving::NAMESPACE.to_owned()),
            body: job,
        }],
    )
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

fn helper(console: &Console, job: &Helper<'_>) -> Value {
    let mut container = json!({
        "name": "files",
        "image": console.serving.helper_image,
        "command": job.command,
        "volumeMounts": [{ "name": "data", "mountPath": "/data", "readOnly": job.read_only }],
    });
    if let Some(secret) = job.token_secret {
        container["envFrom"] = json!([{ "secretRef": { "name": secret } }]);
    }
    let labels = json!({ PURPOSE: job.purpose, SERVER: job.server });
    json!({
        "apiVersion": "batch/v1",
        "kind": "Job",
        "metadata": { "name": job.name, "namespace": serving::NAMESPACE, "labels": labels },
        "spec": {
            "backoffLimit": 0,
            "ttlSecondsAfterFinished": KEEP_FINISHED_SECONDS,
            "template": {
                "metadata": { "labels": labels },
                "spec": {
                    "nodeName": job.server,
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
    Refusal::Invalid(format!(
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

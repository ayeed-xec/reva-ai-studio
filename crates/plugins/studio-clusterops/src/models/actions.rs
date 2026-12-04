use serde_json::{Value, json};
use studio_auth::secret::SecretString;
use studio_cluster::kubernetes::Kind;
use studio_plugin::PluginState;
use time::OffsetDateTime;
use uuid::Uuid;

use super::check::gigabytes;
use super::copy::CopySeed;
use super::transfers::{COPY, DOWNLOAD};
use super::{
    FOLDER, FolderKind, HF_TOKEN_NAME, PURPOSE, SCAN, SERVER, find, latest_scan, runtimes,
    tier_of_server, uploads,
};
use crate::actions::{Call, Draft, Refusal};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::nodes;
use crate::objects::Node;
use crate::serving;

const TOKEN_SECRET_PREFIX: &str = "hf-";
const TOKEN_KEY: &str = "HF_TOKEN";
const RECEIVER: &str = include_str!("receive.py");
const RECEIVER_PORT: u16 = 8080;
const COPY_DEADLINE_SECONDS: u64 = 172_800;
const DOWNLOAD_SCRIPT: &str = "if [ -e \"$DEST\" ]; then echo \"$DEST is already there\" >&2; exit 1; fi\nPART=\"$(dirname \"$DEST\")/.$(basename \"$DEST\").partial\"\nmkdir -p \"$PART\" || exit 1\nset -- hf download \"$REPOSITORY\" --local-dir \"$PART\"\nif [ \"$KIND\" = dataset ]; then set -- \"$@\" --repo-type dataset; fi\n\"$@\" &\nrunning=$!\nwhile kill -0 \"$running\" 2>/dev/null; do\n  printf 'progress\\t%s\\n' \"$(du -sk \"$PART\" | cut -f1)\"\n  sleep 15\ndone\nwait \"$running\"\nfinished=$?\nprintf 'progress\\t%s\\n' \"$(du -sk \"$PART\" | cut -f1)\"\n[ \"$finished\" -eq 0 ] || exit \"$finished\"\nmv \"$PART\" \"$DEST\"\n";

const KEEP_FINISHED_SECONDS: u32 = 604_800;
const LONGEST_FOLDER: usize = 128;
const LONGEST_REPOSITORY_PART: usize = 96;
const SCAN_SCRIPT: &str = "cd /data || exit 1\nfor kind in models datasets; do\n  [ -d \"$kind\" ] || continue\n  for dir in \"$kind\"/*/; do\n    [ -d \"$dir\" ] || continue\n    name=$(basename \"$dir\")\n    size=$(du -sk \"$dir\" | cut -f1)\n    tools=0\n    if grep -qs -e '\"tools\"' -e 'tool_call' \"$dir\"tokenizer_config.json \"$dir\"chat_template*; then tools=1; fi\n    printf '%s\\t%s\\t%s\\t%s\\n' \"$kind\" \"$size\" \"$tools\" \"$name\"\n    [ \"$kind\" = models ] || continue\n    for file in \"$dir\"*; do\n      [ -f \"$file\" ] && printf 'file\\t%s\\t%s\\n' \"$name\" \"$(basename \"$file\")\"\n    done\n    if [ -f \"$dir\"config.json ] && [ \"$(wc -c < \"$dir\"config.json)\" -le 1048576 ]; then\n      printf 'config\\t%s\\t' \"$name\"\n      tr '\\n\\r\\t' '   ' < \"$dir\"config.json\n      printf '\\n'\n    fi\n  done\ndone\n";

struct Helper<'a> {
    name: String,
    server: &'a str,
    purpose: &'a str,
    command: &'a [&'a str],
    read_only: bool,
    env_from: Option<&'a str>,
    env: Value,
    folder: Option<&'a str>,
    port: Option<u16>,
}

impl<'a> Helper<'a> {
    fn new(name: String, server: &'a str, purpose: &'a str, command: &'a [&'a str]) -> Self {
        Self {
            name,
            server,
            purpose,
            command,
            read_only: false,
            env_from: None,
            env: json!([]),
            folder: None,
            port: None,
        }
    }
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
            read_only: true,
            ..Helper::new(
                format!("{SCAN}-{server}-{}", now.unix_timestamp()),
                server,
                SCAN,
                &["sh", "-c", SCAN_SCRIPT],
            )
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
    if token_secret.is_some_and(|secret| !allowed_token_secret(secret)) {
        return Err(Refusal::Invalid(format!(
            "Give the name of the cluster secret that holds the Hugging Face token. It must start with {TOKEN_SECRET_PREFIX}, such as hf-token, so no other secret is handed to the helper. Leave it empty for a public model or the saved token."
        ))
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
    let saved = saved_token(console, token_secret).await?;
    let name = format!("{DOWNLOAD}-{}", now.unix_timestamp());
    let mut env = json!([
        { "name": "REPOSITORY", "value": repository },
        { "name": "DEST", "value": path },
        { "name": "KIND", "value": if dataset { "dataset" } else { "model" } },
    ]);
    if saved.is_some()
        && let Some(entries) = env.as_array_mut()
    {
        entries.push(json!({
            "name": TOKEN_KEY,
            "valueFrom": { "secretKeyRef": { "name": name, "key": TOKEN_KEY } },
        }));
    }
    let job = helper(
        console,
        &Helper {
            env_from: token_secret,
            env,
            folder: Some(folder),
            ..Helper::new(
                name.clone(),
                server,
                DOWNLOAD,
                &["sh", "-c", DOWNLOAD_SCRIPT],
            )
        },
    );
    let token_line = token_words(token_secret, saved.is_some());
    let mut calls: Vec<Call> = saved.iter().map(|token| token_call(&name, token)).collect();
    calls.push(Call::Create {
        kind: Kind::JOBS,
        namespace: Some(serving::NAMESPACE.to_owned()),
        body: job.clone(),
    });
    Ok(Draft::guarded(
        format!("Download {repository} to {server}"),
        vec![
            format!(
                "A helper program on {server} downloads {repository} from Hugging Face into {}.",
                host_path(console, kind, folder)
            ),
            "Large models take an hour or more. The download goes on if you close this page; its progress shows on the Model files page, and Check folder sizes afterwards checks the files. The files arrive in a hidden .partial folder and take their name only when the whole download has finished, so a failed download never looks ready; start it again to resume.".to_owned(),
            token_line,
        ],
        json!({ "server": server, "folder": host_path(console, kind, folder), "there": false }),
        job,
        calls,
    ))
}

async fn saved_token(
    console: &Console,
    token_secret: Option<&str>,
) -> Result<Option<SecretString>, ConsoleFailure> {
    match (token_secret, &console.secrets) {
        (None, Some(secrets)) => secrets.read(HF_TOKEN_NAME).await.map_err(|error| {
            ConsoleFailure::Missing(format!(
                "The saved Hugging Face token could not be read: {error}."
            ))
        }),
        _ => Ok(None),
    }
}

fn allowed_token_secret(secret: &str) -> bool {
    valid_object_name(secret) && secret.starts_with(TOKEN_SECRET_PREFIX)
}

fn token_call(name: &str, token: &SecretString) -> Call {
    Call::Create {
        kind: Kind::SECRETS,
        namespace: Some(serving::NAMESPACE.to_owned()),
        body: json!({
            "apiVersion": "v1",
            "kind": "Secret",
            "metadata": { "name": name, "namespace": serving::NAMESPACE, "labels": { PURPOSE: DOWNLOAD } },
            "type": "Opaque",
            "stringData": { TOKEN_KEY: token.expose() },
        }),
    }
}

fn token_words(token_secret: Option<&str>, saved: bool) -> String {
    match (token_secret, saved) {
        (Some(secret), _) => format!(
            "It signs in with the token kept in the cluster secret {secret}. The studio never reads or stores the token."
        ),
        (None, true) => format!(
            "It signs in with the Hugging Face token saved under Settings, Connections. The console copies the token into a cluster secret for this download only, which the helper reads as {TOKEN_KEY} and which is removed when the download ends; the token never appears in a command, on this page or in the change history."
        ),
        (None, false) => "It downloads without signing in, which works only for public models. For a gated model, save a Hugging Face token under Settings, Connections first.".to_owned(),
    }
}

pub(crate) async fn copy_upload(
    state: &PluginState,
    console: &Console,
    upload: Uuid,
    tier: &str,
    now: OffsetDateTime,
) -> Result<Draft, ConsoleFailure> {
    if !console.serving.tiers.iter().any(|known| known == tier) {
        return Err(Refusal::Invalid(format!(
            "{tier} is not a serving tier. Pick one of {}.",
            console.serving.tiers.join(", ")
        ))
        .into());
    }
    let staged = uploads::ready(state, console, upload).await?;
    let folder = staged.folder.as_str();
    let (targets, unchecked) = copy_targets(console, tier, folder).await?;
    let stamp = now.unix_timestamp();
    let secret = format!("{COPY}-{stamp}");
    let ticket = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let mut calls = vec![Call::Create {
        kind: Kind::SECRETS,
        namespace: Some(serving::NAMESPACE.to_owned()),
        body: json!({
            "apiVersion": "v1",
            "kind": "Secret",
            "metadata": { "name": secret, "namespace": serving::NAMESPACE, "labels": { PURPOSE: COPY } },
            "type": "Opaque",
            "stringData": { "RECEIVE_TICKET": ticket },
        }),
    }];
    let mut jobs = Vec::new();
    let mut shown = Vec::new();
    for server in &targets {
        let job = helper(
            console,
            &Helper {
                env: json!([
                    { "name": "FOLDER", "value": folder },
                    { "name": "RECEIVE_TICKET", "valueFrom": { "secretKeyRef": { "name": secret, "key": "RECEIVE_TICKET" } } },
                ]),
                folder: Some(folder),
                port: Some(RECEIVER_PORT),
                ..Helper::new(
                    format!("{COPY}-{stamp}-{server}"),
                    server,
                    COPY,
                    &["python3", "-u", "-c", RECEIVER],
                )
            },
        );
        jobs.push((server.clone(), format!("{COPY}-{stamp}-{server}")));
        calls.push(Call::Create {
            kind: Kind::JOBS,
            namespace: Some(serving::NAMESPACE.to_owned()),
            body: job.clone(),
        });
        shown.push(job);
    }
    let mut impact = vec![
        format!(
            "A small helper starts on {} and receives the {} files of {folder} ({} GB) from the studio, into {} on each.",
            targets.join(" and "),
            staged.files.len(),
            gigabytes(staged.total_bytes),
            host_path(console, FolderKind::Model, folder)
        ),
        "The files travel through the cluster's own connection, so nothing else needs to be opened. If the studio restarts, the copy picks up where it stopped.".to_owned(),
        "The files appear under their final name only when every file has arrived complete, so no engine can load half a model.".to_owned(),
    ];
    impact.extend(unchecked.iter().map(|server| {
        format!("The folders on {server} have not been checked yet, so the console cannot tell whether {folder} is already there; the copy stops if it is.")
    }));
    let mut draft = Draft::guarded(
        format!("Copy the uploaded model {folder} to the {tier} tier"),
        impact,
        json!({ "upload": upload, "folder": folder, "tier": tier, "servers": targets }),
        json!({ "jobs": shown }),
        calls,
    );
    draft.copy = Some(CopySeed {
        upload,
        ticket,
        jobs,
    });
    Ok(draft)
}

async fn copy_targets(
    console: &Console,
    tier: &str,
    folder: &str,
) -> Result<(Vec<String>, Vec<String>), ConsoleFailure> {
    let servers: Vec<Node> = console.cluster.list(Kind::NODES, None, &[]).await?;
    let targets: Vec<String> = servers
        .iter()
        .filter(|server| tier_of_server(console, server) == Some(tier))
        .map(|server| server.metadata.name.clone())
        .collect();
    if targets.is_empty() {
        return Err(Refusal::NotAllowed(format!(
            "No server belongs to the {tier} tier. Give a server that group on the Servers page first."
        ))
        .into());
    }
    let runtimes = runtimes(console).await?;
    let mut unchecked = Vec::new();
    for server in &targets {
        match latest_scan(console, server, tier, &runtimes).await? {
            Some(scan) if find(Some(&scan), FolderKind::Model, folder).is_some() => {
                return Err(Refusal::NothingToChange(format!(
                    "{folder} is already on {server}. Pick another folder name for the upload, or remove the old folder first."
                ))
                .into());
            }
            Some(_) => {}
            None => unchecked.push(server.clone()),
        }
    }
    Ok((targets, unchecked))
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
        &Helper::new(
            format!("model-remove-{}", now.unix_timestamp()),
            server,
            "model-remove",
            &["rm", "-rf", "--", path.as_str()],
        ),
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
    if let Some(secret) = job.env_from {
        container["envFrom"] = json!([{ "secretRef": { "name": secret } }]);
    }
    if job
        .env
        .as_array()
        .is_some_and(|entries| !entries.is_empty())
    {
        container["env"] = job.env.clone();
    }
    if let Some(port) = job.port {
        container["ports"] = json!([{ "name": "receive", "containerPort": port }]);
    }
    let labels = json!({ PURPOSE: job.purpose, SERVER: job.server });
    let mut metadata =
        json!({ "name": job.name, "namespace": serving::NAMESPACE, "labels": labels });
    if let Some(folder) = job.folder {
        metadata["annotations"] = json!({ FOLDER: folder });
    }
    let mut spec = json!({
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
    });
    if job.port.is_some() {
        spec["activeDeadlineSeconds"] = json!(COPY_DEADLINE_SECONDS);
    }
    json!({ "apiVersion": "batch/v1", "kind": "Job", "metadata": metadata, "spec": spec })
}

pub(crate) fn not_a_folder(folder: &str) -> Refusal {
    Refusal::Invalid(format!(
        "`{folder}` is not a folder name. Use letters, digits, `.`, `_` and `-`, such as Qwen2.5-7B-Instruct."
    ))
}

pub(crate) fn valid_folder(name: &str) -> bool {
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
    fn hands_only_hugging_face_secrets_to_the_helper() {
        assert!(allowed_token_secret("hf-token"));
        assert!(!allowed_token_secret("model-copy-1796115600"));
        assert!(!allowed_token_secret("reva-studio-db"));
        assert!(!allowed_token_secret("hf-"));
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

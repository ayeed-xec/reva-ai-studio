use std::collections::BTreeSet;

use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use studio_plugin::{Caller, IdempotencyKey, Job, PluginState};
use studio_ports::blobs::BlobKey;
use time::Duration;
use uuid::Uuid;

use crate::account::Connection;
use crate::account::{self, Desk, Outcome, signed, size_text, unsigned};
use crate::api::{Machine, Push, Pushed, short};
use crate::error::KaggleError;
use crate::ports::{FolderError, LabNotebook};
use crate::store::{self, RunRow};
use crate::unzip;
use crate::view::{OutputFileView, OutputList, OutputView, RunDraft, RunView};

const MAX_NOTEBOOK_BYTES: usize = 20 * 1_024 * 1_024;
const MAX_SOURCES: usize = 20;
const MAX_TITLE_CHARS: usize = 50;
const MAX_OUTPUT_FILES: usize = 500;
const MAX_OUTPUT_FILE_BYTES: u64 = 256 * 1_024 * 1_024;
const REFRESH_AFTER: Duration = Duration::seconds(15);
const REFRESH_AT_ONCE: usize = 5;
const SETUP_TAG: &str = "reva-kaggle-setup";
const LOG_FILE: &str = "kaggle-log.txt";
const OUTPUT_FOLDER: &str = "kaggle-output";
const NOT_UNDERSTOOD: &str = "Tick the box to confirm you understand that this uses your own Kaggle GPU quota and sends your notebook and its data to Kaggle, outside the college.";
const NOT_YOURS: &str = "There is no Kaggle run with that id that is yours.";

#[derive(Serialize, Deserialize)]
pub(crate) struct PullJob {
    pub(crate) run: Uuid,
}

impl Job for PullJob {
    const KIND: &'static str = "kaggle.pull_output";
}

fn finished(status: &str) -> bool {
    matches!(status, "complete" | "error" | "cancelled")
}

fn view(row: RunRow) -> RunView {
    RunView {
        finished: finished(&row.status),
        output: OutputView {
            status: row.output_status,
            message: row.output_message,
            files: u32::try_from(row.output_files).unwrap_or(0),
            bytes: unsigned(row.output_bytes),
            folder: row.output_folder,
        },
        id: row.id,
        lab_id: row.lab_id,
        lab_title: row.lab_title,
        kernel: row.kernel,
        url: row.url,
        version: row.version,
        sources: row.sources,
        gpu: row.gpu,
        internet: row.internet,
        status: row.status,
        failure: row.failure,
        created_at: row.created_at,
    }
}

pub(crate) fn kernel_title(lab: &str) -> String {
    let words: String = lab
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                ' '
            }
        })
        .collect();
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = format!("REVA {words}");
    title
        .chars()
        .take(MAX_TITLE_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub(crate) fn kernel_slug(title: &str) -> String {
    let mut slug = String::new();
    for character in title.chars().flat_map(char::to_lowercase) {
        if character.is_ascii_alphanumeric() {
            slug.push(character);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_owned()
}

pub(crate) fn with_links(mut notebook: Value, links: &[(String, String)]) -> Value {
    if links.is_empty() {
        return notebook;
    }
    let pairs = links
        .iter()
        .map(|(studio, kaggle)| format!("(\"{studio}\", \"{kaggle}\")"))
        .collect::<Vec<_>>()
        .join(", ");
    let source = [
        "import glob, os\n".to_owned(),
        "studio = os.path.expanduser(\"~/datasets\")\n".to_owned(),
        "os.makedirs(studio, exist_ok=True)\n".to_owned(),
        format!("for name, kaggle in [{pairs}]:\n"),
        "    found = [p for p in [f\"/kaggle/input/{kaggle}\", *glob.glob(f\"/kaggle/input/*/{kaggle}\"), *glob.glob(f\"/kaggle/input/*/*/{kaggle}\")] if os.path.isdir(p)]\n".to_owned(),
        "    link = os.path.join(studio, name)\n".to_owned(),
        "    if found and not os.path.exists(link):\n".to_owned(),
        "        os.symlink(found[0], link)\n".to_owned(),
        "print(\"Kaggle data is linked under ~/datasets, as in REVA AI Studio.\")".to_owned(),
    ];
    let cell = json!({
        "cell_type": "code",
        "execution_count": null,
        "metadata": { "tags": [SETUP_TAG] },
        "outputs": [],
        "source": source,
    });
    if let Some(cells) = notebook.get_mut("cells").and_then(Value::as_array_mut) {
        cells.insert(0, cell);
    }
    notebook
}

fn notebook_value(text: &str) -> Outcome<Value> {
    if text.len() > MAX_NOTEBOOK_BYTES {
        return Err(KaggleError::TooLarge(
            "This notebook is bigger than 20 MB. Clear the large outputs (Edit, then Clear Outputs of All Cells), save, and try again.".to_owned(),
        ));
    }
    let value: Value = serde_json::from_str(text)
        .map_err(|_| KaggleError::Invalid("This is not a Jupyter notebook.".to_owned()))?;
    if value.get("cells").is_some_and(Value::is_array) {
        Ok(value)
    } else {
        Err(KaggleError::Invalid(
            "This is not a Jupyter notebook.".to_owned(),
        ))
    }
}

fn push_refusal(error: &str) -> KaggleError {
    let lower = error.to_lowercase();
    if lower.contains("phone") || lower.contains("verif") {
        KaggleError::Refused(
            "Kaggle needs your account to be phone-verified before it allows GPU or internet. Verify it in your Kaggle account settings, then try again.".to_owned(),
        )
    } else if lower.contains("quota") {
        KaggleError::Refused(format!(
            "Kaggle says your GPU quota is used up for this week: {}. It refills each week; try again then, or run without GPU.",
            short(error)
        ))
    } else {
        KaggleError::Refused(format!(
            "Kaggle did not accept the notebook: {}",
            short(error)
        ))
    }
}

fn notebook_text(lab: &LabNotebook, sent: Option<String>) -> Outcome<String> {
    if lab.on_server {
        lab.text.clone().ok_or_else(|| {
            KaggleError::Refused(
                "Start your notebook first, then press Run on Kaggle GPU again.".to_owned(),
            )
        })
    } else {
        sent.filter(|text| !text.trim().is_empty()).ok_or_else(|| {
            KaggleError::Invalid(
                "Open the notebook first so the studio can send it to Kaggle.".to_owned(),
            )
        })
    }
}

async fn push(
    desk: &Desk,
    connection: &Connection,
    kernel: &str,
    title: &str,
    notebook: &Value,
    sources: &[String],
    machine: Machine,
) -> Outcome<Pushed> {
    let body =
        serde_json::to_string(notebook).map_err(|error| KaggleError::Invalid(error.to_string()))?;
    let pushed = desk
        .kaggle
        .push(
            &connection.credentials(),
            &Push {
                slug: kernel,
                new_title: title,
                text: &body,
                language: "python",
                kernel_type: "notebook",
                is_private: true,
                machine,
                dataset_data_sources: sources,
                competition_data_sources: &[],
                kernel_data_sources: &[],
                model_data_sources: &[],
                category_ids: &[],
            },
        )
        .await?;
    if let Some(error) = pushed
        .error
        .as_deref()
        .filter(|error| !error.trim().is_empty())
    {
        return Err(push_refusal(error));
    }
    if let Some(invalid) = pushed
        .invalid_dataset_sources
        .as_ref()
        .filter(|list| !list.is_empty())
    {
        return Err(KaggleError::Refused(format!(
            "Kaggle could not find these datasets: {}. Check that they still exist on Kaggle.",
            invalid.join(", ")
        )));
    }
    Ok(pushed)
}

pub(crate) async fn start(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    draft: RunDraft,
) -> Outcome<RunView> {
    if !draft.understood {
        return Err(KaggleError::Invalid(NOT_UNDERSTOOD.to_owned()));
    }
    let wanted: BTreeSet<Uuid> = draft.sources.iter().copied().collect();
    if wanted.len() > MAX_SOURCES {
        return Err(KaggleError::Invalid(format!(
            "Choose at most {MAX_SOURCES} Kaggle datasets for one run."
        )));
    }
    let owner = caller.user().as_uuid();
    let connection = account::connection(state, desk, owner).await?;
    let lab = desk.folders.notebook(owner, draft.lab_id).await?;
    let text = notebook_text(&lab, draft.notebook)?;
    let ids: Vec<Uuid> = wanted.into_iter().collect();
    let imports = store::done_imports(state.db.pool(), owner, &ids).await?;
    if imports.len() != ids.len() {
        return Err(KaggleError::Invalid(
            "One of the chosen Kaggle datasets is not imported yet, or is not yours. Refresh the page and choose again.".to_owned(),
        ));
    }
    let sources: Vec<String> = imports.iter().map(|row| row.reference.clone()).collect();
    let links: Vec<(String, String)> = imports
        .iter()
        .filter_map(|row| {
            let slug = row.dataset_slug.clone()?;
            let kaggle = row.reference.split_once('/')?.1.to_owned();
            Some((slug, kaggle))
        })
        .collect();
    let notebook = with_links(notebook_value(&text)?, &links);
    let title = kernel_title(&lab.title);
    let kernel = format!("{}/{}", connection.username, kernel_slug(&title));
    let machine = Machine {
        enable_gpu: draft.gpu,
        enable_tpu: false,
        enable_internet: draft.internet,
    };
    let pushed = push(
        desk,
        &connection,
        &kernel,
        &title,
        &notebook,
        &sources,
        machine,
    )
    .await?;
    let url = pushed
        .url
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
        .unwrap_or_else(|| {
            desk.settings
                .site
                .join(&format!("code/{kernel}"))
                .map_or_else(
                    |_| format!("https://www.kaggle.com/code/{kernel}"),
                    String::from,
                )
        });
    let id = Uuid::now_v7();
    store::insert_run(
        state.db.pool(),
        &store::NewRun {
            id,
            owner,
            lab: draft.lab_id,
            lab_title: &lab.title,
            kernel: &kernel,
            url: &url,
            version: pushed.version_number,
            sources: &sources,
            gpu: draft.gpu,
            internet: draft.internet,
            at: state.clock.now(),
        },
    )
    .await?;
    owned(state, owner, id).await.map(view)
}

async fn owned(state: &PluginState, owner: Uuid, id: Uuid) -> Outcome<RunRow> {
    store::run(state.db.pool(), id)
        .await?
        .filter(|row| row.owner_id == owner)
        .ok_or_else(|| KaggleError::NotFound(NOT_YOURS.to_owned()))
}

fn kaggle_status(text: &str) -> Option<&'static str> {
    let word = text
        .rsplit('.')
        .next()
        .unwrap_or(text)
        .replace('_', "")
        .to_lowercase();
    match word.as_str() {
        "queued" | "new" | "newscript" => Some("queued"),
        "running" => Some("running"),
        "complete" => Some("complete"),
        "error" => Some("error"),
        "cancelrequested" | "cancelacknowledged" => Some("cancelled"),
        _ => None,
    }
}

async fn refresh(state: &PluginState, desk: &Desk, row: &mut RunRow) -> Outcome<()> {
    let now = state.clock.now();
    if finished(&row.status) || row.checked_at + REFRESH_AFTER > now {
        return Ok(());
    }
    let connection = match account::connection(state, desk, row.owner_id).await {
        Ok(connection) => connection,
        Err(KaggleError::NotConnected(_)) => return Ok(()),
        Err(error) => return Err(error),
    };
    let Some((user, slug)) = row.kernel.split_once('/') else {
        return Ok(());
    };
    match desk
        .kaggle
        .status(&connection.credentials(), user, slug)
        .await
    {
        Ok(answer) => {
            let status = kaggle_status(&answer.status)
                .unwrap_or(row.status.as_str())
                .to_owned();
            let failure = answer
                .failure_message
                .filter(|text| !text.trim().is_empty())
                .map(|text| short(&text));
            store::set_status(state.db.pool(), row.id, &status, failure.as_deref(), now).await?;
            row.status = status;
            row.failure = failure;
        }
        Err(failure) => {
            tracing::warn!(run = %row.id, error = %failure, "a Kaggle run's status could not be read");
            store::checked(state.db.pool(), row.id, now).await?;
        }
    }
    row.checked_at = now;
    Ok(())
}

pub(crate) async fn list(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    lab: Option<Uuid>,
) -> Outcome<Vec<RunView>> {
    let mut rows = store::runs_of(state.db.pool(), caller.user().as_uuid(), lab).await?;
    for row in rows
        .iter_mut()
        .filter(|row| !finished(&row.status))
        .take(REFRESH_AT_ONCE)
    {
        refresh(state, desk, row).await?;
    }
    Ok(rows.into_iter().map(view).collect())
}

pub(crate) async fn detail(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    id: Uuid,
) -> Outcome<RunView> {
    let mut row = owned(state, caller.user().as_uuid(), id).await?;
    refresh(state, desk, &mut row).await?;
    Ok(view(row))
}

pub(crate) async fn pull(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    id: Uuid,
) -> Outcome<RunView> {
    let owner = caller.user().as_uuid();
    let mut row = owned(state, owner, id).await?;
    refresh(state, desk, &mut row).await?;
    if !matches!(row.status.as_str(), "complete" | "error") {
        return Err(KaggleError::Refused(
            "The run has not finished yet. Pull its output when Kaggle says it is complete."
                .to_owned(),
        ));
    }
    if !store::claim_output(state.db.pool(), id, state.clock.now()).await? {
        return Err(KaggleError::Refused(
            "The output is already being pulled. Wait a moment and refresh.".to_owned(),
        ));
    }
    state
        .jobs
        .enqueue(
            &PullJob { run: id },
            &IdempotencyKey::new(Uuid::now_v7().to_string())
                .map_err(|error| KaggleError::Invalid(error.to_string()))?,
        )
        .await?;
    owned(state, owner, id).await.map(view)
}

pub(crate) async fn run_pull(state: &PluginState, desk: &Desk, run: Uuid) -> Outcome<()> {
    let Some(row) = store::run(state.db.pool(), run).await? else {
        return Ok(());
    };
    if row.output_status != "waiting" {
        return Ok(());
    }
    store::set_output(state.db.pool(), run, "pulling", None, state.clock.now()).await?;
    match pull_files(state, desk, &row).await {
        Ok(pulled) => {
            store::finish_output(
                state.db.pool(),
                run,
                i32::try_from(pulled.files).unwrap_or(i32::MAX),
                signed(pulled.bytes),
                pulled.folder.as_deref(),
                &pulled.message,
                state.clock.now(),
            )
            .await?;
        }
        Err(error) => {
            if error.problem().status().is_server_error() {
                tracing::warn!(%run, %error, "a Kaggle run's output could not be pulled");
            }
            store::set_output(
                state.db.pool(),
                run,
                "failed",
                Some(&error.for_person()),
                state.clock.now(),
            )
            .await?;
        }
    }
    Ok(())
}

struct Pulled {
    files: usize,
    bytes: u64,
    folder: Option<String>,
    message: String,
}

pub(crate) fn output_folder(row: &RunRow) -> String {
    row.version.map_or_else(
        || {
            let simple = row.id.simple().to_string();
            format!("{OUTPUT_FOLDER}/run-{}", simple.get(..8).unwrap_or(&simple))
        },
        |version| format!("{OUTPUT_FOLDER}/version-{version}"),
    )
}

fn output_path(name: &str) -> Option<String> {
    let name = name.trim().trim_start_matches('/');
    let name = name.strip_prefix("kaggle/working/").unwrap_or(name);
    (unzip::safe_path(name) && name != LOG_FILE).then(|| name.to_owned())
}

fn log_text(log: &str) -> String {
    #[derive(Deserialize)]
    struct Line {
        #[serde(default)]
        data: String,
    }
    serde_json::from_str::<Vec<Line>>(log).map_or_else(
        |_| log.to_owned(),
        |lines| lines.into_iter().map(|line| line.data).collect(),
    )
}

async fn forget(desk: &Desk, keys: Vec<String>) {
    for key in keys {
        let removed = match BlobKey::new(key.clone()) {
            Ok(blob) => desk
                .files
                .delete(&blob)
                .await
                .map_err(|error| error.to_string()),
            Err(error) => Err(error.to_string()),
        };
        if let Err(error) = removed {
            tracing::warn!(%error, key, "an old Kaggle output file could not be removed");
        }
    }
}

async fn download(desk: &Desk, url: &str, limit: u64) -> Outcome<Vec<u8>> {
    let response = desk.kaggle.fetch(url).await?;
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| {
            tracing::warn!(error = %error.without_url(), "a Kaggle output download stopped part-way");
            KaggleError::Unreachable(
                "An output file stopped downloading part-way. Pull the output again.".to_owned(),
            )
        })?;
        if u64::try_from(bytes.len() + chunk.len()).unwrap_or(u64::MAX) > limit {
            return Err(KaggleError::TooLarge(format!(
                "The run's output is larger than the studio pulls back ({} in all, {} for one file). Download it from Kaggle instead.",
                size_text(desk.settings.max_output_bytes),
                size_text(MAX_OUTPUT_FILE_BYTES)
            )));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn keep_file(
    state: &PluginState,
    desk: &Desk,
    row: &RunRow,
    index: usize,
    path: &str,
    bytes: Vec<u8>,
) -> Outcome<()> {
    let key = BlobKey::new(format!("kaggle/runs/{}/{index}", row.id))
        .map_err(|error| KaggleError::Invalid(error.to_string()))?;
    let length = signed(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
    desk.files.put(&key, bytes).await?;
    store::insert_output(state.db.pool(), row.id, path, key.as_str(), length).await?;
    Ok(())
}

async fn pull_files(state: &PluginState, desk: &Desk, row: &RunRow) -> Outcome<Pulled> {
    let connection = account::connection(state, desk, row.owner_id).await?;
    let (user, slug) = row
        .kernel
        .split_once('/')
        .ok_or_else(|| KaggleError::NotFound(NOT_YOURS.to_owned()))?;
    let output = desk
        .kaggle
        .output(&connection.credentials(), user, slug)
        .await?;
    let old = store::clear_outputs(state.db.pool(), row.id).await?;
    forget(desk, old).await;
    let mut total: u64 = 0;
    let mut kept: Vec<(String, u64)> = Vec::new();
    for (index, file) in output.files.iter().take(MAX_OUTPUT_FILES).enumerate() {
        let Some(path) = output_path(&file.file_name) else {
            tracing::warn!(name = %file.file_name, "a Kaggle output file has a name the studio cannot keep");
            continue;
        };
        let left = desk.settings.max_output_bytes.saturating_sub(total);
        let bytes = download(desk, &file.url, left.min(MAX_OUTPUT_FILE_BYTES)).await?;
        let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        total = total.saturating_add(length);
        keep_file(state, desk, row, index, &path, bytes).await?;
        kept.push((path, length));
    }
    if let Some(log) = output.log.filter(|log| !log.trim().is_empty()) {
        let text = log_text(&log).into_bytes();
        let length = u64::try_from(text.len()).unwrap_or(u64::MAX);
        total = total.saturating_add(length);
        keep_file(state, desk, row, MAX_OUTPUT_FILES, LOG_FILE, text).await?;
        kept.push((LOG_FILE.to_owned(), length));
    }
    let count = kept.len();
    let what = format!(
        "{count} {} ({})",
        if count == 1 { "file" } else { "files" },
        size_text(total)
    );
    if count == 0 {
        return Ok(Pulled {
            files: 0,
            bytes: 0,
            folder: None,
            message: "The run left no output files.".to_owned(),
        });
    }
    let folder = output_folder(row);
    let placed = place(state, desk, row, &folder).await;
    let (folder, message) = match placed {
        Ok(()) => (
            Some(folder.clone()),
            format!("Put {what} in {folder} in your notebook."),
        ),
        Err(FolderError::InBrowser) => (
            None,
            format!(
                "{what} are ready. Press Put in my notebook on the lab page to add them to {folder}."
            ),
        ),
        Err(FolderError::NotRunning) => (
            None,
            format!(
                "{what} are ready. Start your notebook, then press Pull output again to put them in {folder}."
            ),
        ),
        Err(error) => {
            tracing::warn!(run = %row.id, %error, "Kaggle output could not be put in the notebook");
            (
                None,
                format!(
                    "{what} are ready, but they could not be put in your notebook just now. Pull the output again in a minute."
                ),
            )
        }
    };
    Ok(Pulled {
        files: count,
        bytes: total,
        folder,
        message,
    })
}

async fn place(
    state: &PluginState,
    desk: &Desk,
    row: &RunRow,
    folder: &str,
) -> Result<(), FolderError> {
    let files = store::outputs(state.db.pool(), row.id)
        .await
        .map_err(|error| FolderError::Unavailable(error.to_string()))?;
    for file in files {
        let key = BlobKey::new(file.blob_key)
            .map_err(|error| FolderError::Unavailable(error.to_string()))?;
        let bytes = desk
            .files
            .get(&key)
            .await
            .map_err(|error| FolderError::Unavailable(error.to_string()))?;
        desk.folders
            .put_file(
                row.owner_id,
                row.lab_id,
                &format!("{folder}/{}", file.path),
                &bytes,
            )
            .await?;
    }
    Ok(())
}

pub(crate) async fn outputs(state: &PluginState, caller: &Caller, id: Uuid) -> Outcome<OutputList> {
    let row = owned(state, caller.user().as_uuid(), id).await?;
    let files = store::outputs(state.db.pool(), id).await?;
    Ok(OutputList {
        folder: output_folder(&row),
        files: files
            .into_iter()
            .map(|file| OutputFileView {
                path: file.path,
                bytes: unsigned(file.bytes),
            })
            .collect(),
    })
}

pub(crate) async fn output_file(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    id: Uuid,
    path: &str,
) -> Outcome<Vec<u8>> {
    owned(state, caller.user().as_uuid(), id).await?;
    let file = store::outputs(state.db.pool(), id)
        .await?
        .into_iter()
        .find(|file| file.path == path)
        .ok_or_else(|| {
            KaggleError::NotFound("This run has no output file with that name.".to_owned())
        })?;
    let key =
        BlobKey::new(file.blob_key).map_err(|error| KaggleError::Invalid(error.to_string()))?;
    Ok(desk.files.get(&key).await?)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{kaggle_status, kernel_slug, kernel_title, log_text, output_path, with_links};

    #[test]
    fn kernel_names_follow_the_lab_title_as_kaggle_does() {
        let title = kernel_title("Lab 3: CNNs & Transfer Learning!");
        assert_eq!(title, "REVA Lab 3 CNNs Transfer Learning");
        assert_eq!(kernel_slug(&title), "reva-lab-3-cnns-transfer-learning");
        assert!(kernel_title(&"x".repeat(200)).chars().count() <= 50);
    }

    #[test]
    fn imported_data_is_linked_where_the_studio_notebook_looks() {
        let notebook = json!({ "cells": [{ "cell_type": "markdown", "source": ["hi"] }] });
        let linked = with_links(notebook.clone(), &[("iris".to_owned(), "iris".to_owned())]);
        let cells = linked["cells"].as_array().map(Vec::len);
        assert_eq!(cells, Some(2));
        assert_eq!(
            linked["cells"][0]["metadata"]["tags"][0],
            "reva-kaggle-setup"
        );
        let source: String = linked["cells"][0]["source"]
            .as_array()
            .map(|lines| lines.iter().filter_map(|line| line.as_str()).collect())
            .unwrap_or_default();
        assert!(source.contains("(\"iris\", \"iris\")"));
        assert!(source.contains("/kaggle/input/"));
        assert_eq!(with_links(notebook.clone(), &[]), notebook);
    }

    #[test]
    fn kaggle_statuses_are_read_in_either_spelling() {
        assert_eq!(kaggle_status("complete"), Some("complete"));
        assert_eq!(kaggle_status("KernelWorkerStatus.RUNNING"), Some("running"));
        assert_eq!(kaggle_status("CANCEL_ACKNOWLEDGED"), Some("cancelled"));
        assert_eq!(kaggle_status("something new"), None);
    }

    #[test]
    fn output_names_stay_inside_the_output_folder() {
        assert_eq!(
            output_path("submission.csv").as_deref(),
            Some("submission.csv")
        );
        assert_eq!(
            output_path("/kaggle/working/model/w.pt").as_deref(),
            Some("model/w.pt")
        );
        assert_eq!(output_path("../escape"), None);
        assert_eq!(output_path("kaggle-log.txt"), None);
        assert_eq!(
            log_text(r#"[{"stream_name":"stdout","time":1.0,"data":"hello\n"}]"#),
            "hello\n"
        );
        assert_eq!(log_text("plain"), "plain");
    }
}

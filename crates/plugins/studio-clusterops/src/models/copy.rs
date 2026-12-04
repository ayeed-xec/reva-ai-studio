use std::collections::BTreeMap;
use std::io::SeekFrom;
use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use studio_cluster::kubernetes::{Kind, ObjectRef, PodCall, PodPort, Removal};
use studio_plugin::{IdempotencyKey, Job, JobHandler, PluginState};
use time::OffsetDateTime;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use uuid::Uuid;

use super::JOB_NAME;
use super::store::{self, CopyRow, CopyState};
use super::transfers::{PULL_FAILURES, waiting_reason};
use super::uploads::{PlannedFile, files_of, signed, staged_file};
use crate::config::Console;
use crate::current::{SharedConsole, current};
use crate::objects::Pod;
use crate::serving;

const PORT: u16 = 8080;
const PART: u64 = 8 * 1_048_576;
const SLICE: Duration = Duration::from_secs(180);
const TICKET_HEADER: &str = "X-Reva-Ticket";

#[derive(Debug)]
pub(crate) struct CopySeed {
    pub(crate) upload: Uuid,
    pub(crate) ticket: String,
    pub(crate) jobs: Vec<(String, String)>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Push {
    copy: Uuid,
    round: u32,
}

impl Job for Push {
    const KIND: &'static str = "clusterops.copy_model";
    const MAX_ATTEMPTS: NonZeroU32 = NonZeroU32::MIN.saturating_add(29);
}

#[derive(Debug, Deserialize)]
struct Status {
    #[serde(default)]
    exists: bool,
    #[serde(default)]
    files: BTreeMap<String, u64>,
}

#[derive(Debug, Deserialize)]
struct Accepted {
    size: u64,
}

#[derive(Debug, Deserialize)]
struct Finished {
    done: bool,
    #[serde(default)]
    missing: Vec<String>,
    #[serde(default)]
    exists: bool,
}

enum Step {
    Wait(String),
    Stop(String),
    Again(u32),
    Finished(String),
}

pub(crate) async fn record(
    connection: &mut PgConnection,
    seed: &CopySeed,
    at: OffsetDateTime,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let mut ids = Vec::new();
    for (server, job) in &seed.jobs {
        let row = CopyRow {
            id: Uuid::now_v7(),
            upload_id: seed.upload,
            server: server.clone(),
            job: job.clone(),
            ticket: seed.ticket.clone(),
            sent_bytes: 0,
            state: CopyState::Waiting,
            note: String::new(),
            rounds: 0,
        };
        store::insert_copy(&mut *connection, &row, at).await?;
        ids.push(row.id);
    }
    Ok(ids)
}

pub(crate) async fn start(state: &PluginState, copies: &[Uuid]) {
    for copy in copies {
        enqueue(state, *copy, 0).await;
    }
}

async fn enqueue(state: &PluginState, copy: Uuid, round: u32) {
    let queued = match IdempotencyKey::new(format!("copy-{copy}-{round}")) {
        Ok(key) => state
            .jobs
            .enqueue(&Push { copy, round }, &key)
            .await
            .map(|_| ())
            .map_err(|error| error.to_string()),
        Err(error) => Err(error.to_string()),
    };
    if let Err(error) = queued {
        tracing::error!(%copy, %error, "the model copy could not be queued");
    }
}

pub(crate) fn handler(console: SharedConsole) -> JobHandler {
    JobHandler::new(move |job: Push, state: PluginState| {
        let console = current(&console);
        async move { run(&console, &state, job).await }
    })
}

async fn run(console: &Console, state: &PluginState, job: Push) -> Result<(), String> {
    let pool = state.db.pool();
    let Some(mut row) = store::copy(pool, job.copy)
        .await
        .map_err(|error| error.to_string())?
    else {
        return Ok(());
    };
    if matches!(row.state, CopyState::Done | CopyState::Failed) {
        return Ok(());
    }
    let outcome = match store::upload(pool, row.upload_id)
        .await
        .map_err(|error| error.to_string())?
    {
        Some(upload) => push(console, state, &mut row, &files_of(&upload), job.round).await,
        None => Step::Stop("The upload was discarded before the copy finished.".to_owned()),
    };
    let now = state.clock.now();
    let result = match outcome {
        Step::Wait(note) => {
            row.note.clone_from(&note);
            Err(note)
        }
        Step::Stop(note) => {
            row.state = CopyState::Failed;
            row.note = note;
            Ok(())
        }
        Step::Again(round) => {
            row.rounds = row.rounds.saturating_add(1);
            row.note = String::new();
            store::save_copy(pool, &row, now)
                .await
                .map_err(|error| error.to_string())?;
            enqueue(state, row.id, round).await;
            return Ok(());
        }
        Step::Finished(note) => {
            row.state = CopyState::Done;
            row.note = note;
            Ok(())
        }
    };
    store::save_copy(pool, &row, now)
        .await
        .map_err(|error| error.to_string())?;
    if row.state == CopyState::Done {
        tidy(console, state, row.upload_id, &row.job, &row.server).await;
    }
    result
}

fn sent(files: &[PlannedFile], sizes: &BTreeMap<String, u64>) -> u64 {
    files
        .iter()
        .map(|file| sizes.get(&file.path).copied().unwrap_or(0).min(file.bytes))
        .sum()
}

async fn push(
    console: &Console,
    state: &PluginState,
    row: &mut CopyRow,
    files: &[PlannedFile],
    round: u32,
) -> Step {
    let began = Instant::now();
    let pod = match receiver(console, row).await {
        Ok(pod) => pod,
        Err(step) => return step,
    };
    let target = PodPort {
        namespace: serving::NAMESPACE,
        pod: &pod,
        port: PORT,
    };
    let ticket = row.ticket.clone();
    let headers = [(TICKET_HEADER, ticket.as_str())];
    let status: Status = match call(console, &target, "status", &[], &headers, None).await {
        Ok(status) => status,
        Err(error) => return Step::Wait(error),
    };
    if status.exists {
        return Step::Stop(format!(
            "A folder with this name already appeared on {} while the copy waited, so nothing was overwritten. Remove one of them, or upload under another name.",
            row.server
        ));
    }
    row.state = CopyState::Sending;
    let mut sizes = status.files;
    for file in files {
        let mut have = sizes.get(&file.path).copied().unwrap_or(0);
        if have > file.bytes {
            return Step::Stop(format!(
                "{} on {} is larger than the uploaded file. Copy the upload again.",
                file.path, row.server
            ));
        }
        while have < file.bytes {
            if began.elapsed() > SLICE {
                row.sent_bytes = signed(sent(files, &sizes));
                return Step::Again(round.saturating_add(1));
            }
            let length = PART.min(file.bytes - have);
            let part = match read_part(console, row.upload_id, &file.path, have, length).await {
                Ok(part) => part,
                Err(error) => {
                    return Step::Stop(format!(
                        "{} could not be read from the studio's upload folder: {error}. Upload the model again.",
                        file.path
                    ));
                }
            };
            let offset = have.to_string();
            let query = [("path", file.path.as_str()), ("offset", offset.as_str())];
            let accepted: Accepted =
                match call(console, &target, "file", &query, &headers, Some(part)).await {
                    Ok(accepted) => accepted,
                    Err(error) => {
                        row.sent_bytes = signed(sent(files, &sizes));
                        return Step::Wait(error);
                    }
                };
            have = accepted.size;
            sizes.insert(file.path.clone(), have);
            row.sent_bytes = signed(sent(files, &sizes));
            if let Err(error) = store::save_copy(state.db.pool(), row, state.clock.now()).await {
                tracing::warn!(%error, "the copy progress could not be saved");
            }
        }
    }
    let manifest: BTreeMap<&str, u64> = files
        .iter()
        .map(|file| (file.path.as_str(), file.bytes))
        .collect();
    let body = json!({ "files": manifest }).to_string().into_bytes();
    match call::<Finished>(console, &target, "finish", &[], &headers, Some(body)).await {
        Ok(finished) if finished.done => Step::Finished(format!(
            "Every file arrived on {}. Press Check folder sizes there to see the model in the list.",
            row.server
        )),
        Ok(finished) if finished.exists => Step::Stop(format!(
            "A folder with this name already exists on {}, so nothing was overwritten.",
            row.server
        )),
        Ok(finished) => Step::Wait(format!(
            "{} files did not match on {} ({}); sending them again.",
            finished.missing.len(),
            row.server,
            finished.missing.join(", ")
        )),
        Err(error) => Step::Wait(error),
    }
}

async fn receiver(console: &Console, row: &CopyRow) -> Result<String, Step> {
    let selector = format!("{JOB_NAME}={}", row.job);
    let pods: Vec<Pod> = console
        .cluster
        .list(
            Kind::PODS,
            Some(serving::NAMESPACE),
            &[("labelSelector", selector.as_str())],
        )
        .await
        .map_err(|error| Step::Wait(error.to_string()))?;
    let waiting = || {
        Step::Wait(format!(
            "Waiting for the helper on {} to start.",
            row.server
        ))
    };
    let Some(pod) = pods
        .iter()
        .find(|pod| pod.metadata.labels.get(JOB_NAME) == Some(&row.job))
    else {
        return Err(waiting());
    };
    if let Some(reason) = waiting_reason(pod)
        && PULL_FAILURES.contains(&reason.as_str())
    {
        return Err(Step::Stop(format!(
            "The cluster could not fetch the helper image {} on {} ({reason}). Fix helper_image under [clusterops.serving], then copy the upload again.",
            console.serving.helper_image, row.server
        )));
    }
    match pod.status.phase.as_deref() {
        Some("Running") => Ok(pod.metadata.name.clone()),
        Some("Succeeded" | "Failed") => Err(Step::Stop(format!(
            "The helper on {} stopped before the copy finished. Its log is on Fix a problem under {}; copy the upload again.",
            row.server, row.job
        ))),
        _ => Err(waiting()),
    }
}

async fn call<T: for<'de> Deserialize<'de>>(
    console: &Console,
    target: &PodPort<'_>,
    path: &str,
    query: &[(&str, &str)],
    headers: &[(&str, &str)],
    body: Option<Vec<u8>>,
) -> Result<T, String> {
    let method = match (path, &body) {
        ("file", _) => Method::PUT,
        (_, Some(_)) => Method::POST,
        _ => Method::GET,
    };
    let text = console
        .cluster
        .pod_proxy(
            target,
            PodCall {
                method,
                path,
                query,
                headers,
                body,
            },
        )
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("The helper on {} did not answer.", target.pod))?;
    serde_json::from_str(&text)
        .map_err(|_| format!("The helper on {} gave an unexpected answer.", target.pod))
}

async fn read_part(
    console: &Console,
    upload: Uuid,
    path: &str,
    offset: u64,
    length: u64,
) -> Result<Vec<u8>, std::io::Error> {
    let file = staged_file(console, upload, path)
        .ok_or_else(|| std::io::Error::other("uploads are not set up"))?;
    let mut file = File::open(file).await?;
    file.seek(SeekFrom::Start(offset)).await?;
    let mut part = vec![0; usize::try_from(length).unwrap_or(0)];
    file.read_exact(&mut part).await?;
    Ok(part)
}

async fn tidy(console: &Console, state: &PluginState, upload: Uuid, job: &str, server: &str) {
    let Some(batch) = job
        .strip_suffix(server)
        .and_then(|name| name.strip_suffix('-'))
    else {
        return;
    };
    let Ok(copies) = store::copies_of(state.db.pool(), upload).await else {
        return;
    };
    let unfinished = copies.iter().any(|copy| {
        copy.job
            .strip_suffix(copy.server.as_str())
            .and_then(|name| name.strip_suffix('-'))
            == Some(batch)
            && copy.state != CopyState::Done
    });
    if unfinished {
        return;
    }
    let removed = console
        .cluster
        .delete(
            ObjectRef {
                kind: Kind::SECRETS,
                namespace: Some(serving::NAMESPACE),
                name: batch,
            },
            &Removal::default(),
        )
        .await;
    if let Err(error) = removed {
        tracing::warn!(%batch, %error, "the copy ticket could not be removed");
    }
}

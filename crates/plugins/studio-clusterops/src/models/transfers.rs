use serde::Serialize;
use serde_json::Value;
use studio_cluster::kubernetes::{Kind, ObjectRef, Removal};

use super::{FOLDER, JOB_NAME, PURPOSE, SERVER};
use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::objects::Pod;
use crate::serving;

pub(crate) const DOWNLOAD: &str = "model-download";
pub(crate) const COPY: &str = "model-copy";
const SHOWN: usize = 20;
const LOG_LINES: u32 = 200;
const NOTE_LINES: usize = 6;
pub(crate) const UNREADABLE_LOG: &str = "Log not readable (permission): the studio's cluster account may not get pods/log, so progress and failure details are not shown.";
pub(crate) const PULL_FAILURES: [&str; 3] =
    ["ErrImagePull", "ImagePullBackOff", "InvalidImageName"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TransferKind {
    Download,
    Copy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TransferState {
    Starting,
    Running,
    Done,
    Failed,
}

#[derive(Debug, Serialize)]
pub(crate) struct Transfer {
    job: String,
    kind: TransferKind,
    server: String,
    folder: String,
    state: TransferState,
    started_at: String,
    progress_kb: Option<u64>,
    note: Option<String>,
}

pub(crate) async fn recent(console: &Console) -> Result<Vec<Transfer>, ConsoleFailure> {
    let selector = format!("{PURPOSE} in ({DOWNLOAD},{COPY})");
    let mut jobs: Vec<Value> = console
        .cluster
        .list(
            Kind::JOBS,
            Some(serving::NAMESPACE),
            &[("labelSelector", selector.as_str())],
        )
        .await?;
    jobs.retain(|job| {
        matches!(
            job["metadata"]["labels"][PURPOSE].as_str(),
            Some(DOWNLOAD | COPY)
        )
    });
    jobs.sort_by(|left, right| {
        right["metadata"]["creationTimestamp"]
            .as_str()
            .cmp(&left["metadata"]["creationTimestamp"].as_str())
    });
    let mut shown = Vec::new();
    for job in jobs.iter().take(SHOWN) {
        shown.push(transfer(console, job).await?);
    }
    Ok(shown)
}

async fn transfer(console: &Console, job: &Value) -> Result<Transfer, ConsoleFailure> {
    let metadata = &job["metadata"];
    let name = metadata["name"].as_str().unwrap_or_default().to_owned();
    let status = &job["status"];
    let finished = if status["succeeded"].as_u64().unwrap_or(0) > 0 {
        Some(TransferState::Done)
    } else if status["failed"].as_u64().unwrap_or(0) > 0 {
        Some(TransferState::Failed)
    } else {
        None
    };
    if finished.is_some() && metadata["labels"][PURPOSE] == DOWNLOAD {
        forget_token(console, &name).await;
    }
    let selector = format!("{JOB_NAME}={name}");
    let pods: Vec<Pod> = console
        .cluster
        .list(
            Kind::PODS,
            Some(serving::NAMESPACE),
            &[("labelSelector", selector.as_str())],
        )
        .await?;
    let pod = pods
        .iter()
        .find(|pod| pod.metadata.labels.get(JOB_NAME) == Some(&name));
    let waiting = pod.and_then(waiting_reason);
    let log = match pod {
        Some(pod) if pod.status.phase.as_deref() != Some("Pending") => {
            super::readable_log(console, &pod.metadata.name, LOG_LINES).await?
        }
        _ => Some(String::new()),
    };
    let unreadable = log.is_none();
    let log = log.unwrap_or_default();
    let pull_failed = waiting
        .as_deref()
        .is_some_and(|reason| PULL_FAILURES.contains(&reason));
    let state = finished.unwrap_or(match pod {
        _ if pull_failed => TransferState::Failed,
        Some(pod) if pod.status.phase.as_deref() == Some("Running") => TransferState::Running,
        _ => TransferState::Starting,
    });
    let note = if pull_failed {
        Some(format!(
            "The cluster could not fetch the helper image {}. Check helper_image under [clusterops.serving] and the readiness checks on the console overview.",
            console.serving.helper_image
        ))
    } else if unreadable {
        Some(UNREADABLE_LOG.to_owned())
    } else if state == TransferState::Failed {
        Some(last_lines(&log)).filter(|text| !text.is_empty())
    } else {
        None
    };
    Ok(Transfer {
        kind: if metadata["labels"][PURPOSE] == COPY {
            TransferKind::Copy
        } else {
            TransferKind::Download
        },
        server: metadata["labels"][SERVER]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        folder: metadata["annotations"][FOLDER]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        started_at: metadata["creationTimestamp"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        progress_kb: progress(&log),
        job: name,
        state,
        note,
    })
}

pub(crate) fn waiting_reason(pod: &Pod) -> Option<String> {
    pod.status
        .container_statuses
        .iter()
        .find_map(|status| status.state.waiting.as_ref()?.reason.clone())
}

pub(crate) fn progress(log: &str) -> Option<u64> {
    log.lines().rev().find_map(|line| {
        line.strip_prefix("progress\t")
            .and_then(|kilobytes| kilobytes.trim().parse().ok())
    })
}

fn last_lines(log: &str) -> String {
    let kept: Vec<&str> = log
        .lines()
        .filter(|line| !line.starts_with("progress\t") && !line.trim().is_empty())
        .collect();
    kept[kept.len().saturating_sub(NOTE_LINES)..].join("\n")
}

async fn forget_token(console: &Console, job: &str) {
    let removed = console
        .cluster
        .delete(
            ObjectRef {
                kind: Kind::SECRETS,
                namespace: Some(serving::NAMESPACE),
                name: job,
            },
            &Removal::default(),
        )
        .await;
    if let Err(error) = removed {
        tracing::warn!(%job, %error, "the download's token secret could not be removed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_latest_progress_line_and_the_last_error_lines() {
        let log = "progress\t100\nFetching 4 files\nprogress\t2048\n401 Client Error\nAccess to model is restricted\n";

        assert_eq!(progress(log), Some(2048));
        assert_eq!(
            last_lines(log),
            "Fetching 4 files\n401 Client Error\nAccess to model is restricted"
        );
        assert_eq!(progress("nothing yet"), None);
    }
}

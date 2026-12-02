use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::service::{Names, Person};
use crate::store::RunRow;

const LONGEST_REASON: usize = 500;
const LONGEST_SUBJECT: usize = 100;

#[derive(Debug, Serialize)]
pub(crate) struct Runbook {
    pub(crate) id: &'static str,
    title: &'static str,
    purpose: &'static str,
    subject: &'static str,
    steps: &'static [&'static str],
}

pub(crate) const RUNBOOKS: [Runbook; 7] = [
    Runbook {
        id: "gpu_shares",
        title: "Change how a server's GPUs are split into shares",
        purpose: "Every program on the GPUs being changed stops, so plan it for a quiet time and tell people first.",
        subject: "Server",
        steps: &[
            "Open the server on the Servers page. Note who has work or bookings on its GPUs and tell them when the change happens.",
            "On the Servers page, choose Pause new work for the server.",
            "On the Servers page, choose Move all work off, and wait until no program uses its GPUs.",
            "The server administrator applies the new GPU share layout with the GPU operator (the nvidia.com/mig.config label) and waits until it reports success.",
            "Reload the server on the Servers page and check it shows the new GPU shares and their sizes.",
            "If the shares changed, update the GPU share list in the booking settings. Then choose Allow new work for the server.",
        ],
    },
    Runbook {
        id: "data_folders",
        title: "Let an administrator change the model and dataset folders",
        purpose: "Gives a person write access to the shared model and dataset folders on one server. It is done on the server itself, not in the cluster.",
        subject: "Person and server",
        steps: &[
            "Agree which server the person needs, and write the reason below.",
            "The server administrator signs in to that server with their own account.",
            "They run: sudo usermod -aG reva-data followed by the person's account name.",
            "The person signs out of the server and back in, runs id, and checks that reva-data is listed.",
        ],
    },
    Runbook {
        id: "serving_tier",
        title: "Set up a model serving tier",
        purpose: "Builds a tier (Student or Researcher) from nothing: the one-time cluster setup, its volumes, cache server, first engine, embedder and router. Later changes to the tier are made on the Model serving page.",
        subject: "Tier",
        steps: &[
            "On the Model serving page, check that the serving add-on is installed, and on the Spaces page that the serving space exists. Check that the engine, cache and router images are on the tier's server.",
            "Once per cluster, the cluster administrator applies the GPU and plain program types (the nvidia and runc RuntimeClasses) on the control-plane server.",
            "Apply the tier's volume files: the model volume, the cache volume and the embedder's model volume. Each must show Bound. The model volume has the same name as the engine.",
            "Set the cache server's mode in its file: lmcache_driven for whole GPUs, engine_driven for GPU shares, and maxGpuWorkers equal to the number of engines. Apply it and wait until it is running.",
            "For lmcache_driven mode, open the cache server on the Fix a problem page and check its log says accelerator available: True.",
            "Write the first engine's file with the tier's own server label (never copy it from the other tier), the model folder, the served name and the GPU memory share. Apply it.",
            "Apply the embedder and router files. On the Model serving page wait until the router, cache server, embedder and engine are all ready (the engine takes 2-10 minutes).",
            "Apply the tier's sign-in setup (kubectl apply -k rancher/auth/) once the tier is ready, then test a chat on the tier.",
        ],
    },
    Runbook {
        id: "model_token",
        title: "Let the cluster download gated models",
        purpose: "Some Hugging Face models need an account token. The token is kept in a cluster secret that only the download helper reads; it is never typed into the studio.",
        subject: "Secret name",
        steps: &[
            "Create a read-only access token on huggingface.co for the AI Lab account, and accept the licence of each gated model there.",
            "On the control-plane server, create the secret in the serving space with the token under the key HF_TOKEN: kubectl -n <serving space> create secret generic <secret name> --from-literal=HF_TOKEN=<token>. Do not paste the token anywhere else.",
            "On the Model files page, download the gated model and give the secret's name. Check folder sizes when it is done.",
        ],
    },
    Runbook {
        id: "copy_model",
        title: "Copy a model or dataset from your computer",
        purpose: "For files that are not on Hugging Face. A model must be on every server whose tier serves it; datasets go only on the researcher server.",
        subject: "Folder and server",
        steps: &[
            "Pick a folder name with letters, digits, dots, dashes and underscores only.",
            "Copy the folder into the models or datasets folder on the server with scp or rsync, signed in with your own account in the reva-data group.",
            "On the Model files page, press Check folder sizes for that server and check the folder and its size.",
        ],
    },
    Runbook {
        id: "engine_cleanup",
        title: "Clean up after removing an engine",
        purpose: "Removing an engine keeps its model volume, its files and its file in the repository. This decides what to keep so nothing brings the engine back by mistake.",
        subject: "Engine",
        steps: &[
            "Move the engine's file in the repository working copy from tiers to tiers-removed, and commit it, so the next apply does not create the engine again.",
            "Decide whether to keep the model volume with the engine's name. Its files stay on the server either way, because the volume keeps them when it is deleted.",
            "If the model folder is no longer needed by any engine, delete it on the Model files page.",
        ],
    },
    Runbook {
        id: "volume_backup",
        title: "Back up a volume off the cluster and restore it",
        purpose: "A snapshot stays with its volume. A backup is a copy kept outside the cluster, for when the volume itself is lost.",
        subject: "Volume",
        steps: &[
            "On the Backups page, take a snapshot of the volume.",
            "In Longhorn, check that a backup target is set (Settings, Backup Target). If none is set, ask the cluster administrator to add one.",
            "In Longhorn, open the volume, pick the snapshot and choose Create Backup. Wait until the backup shows as completed.",
            "To restore: in Longhorn's Backup page pick the backup, choose Restore, give a new volume name, then point the program's volume claim at it.",
        ],
    },
];

#[derive(Debug, Deserialize)]
pub(crate) struct NewRun {
    runbook: String,
    subject: String,
    reason: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct RunView {
    id: Uuid,
    runbook: &'static str,
    title: &'static str,
    subject: String,
    reason: String,
    started_by: Person,
    #[serde(with = "time::serde::rfc3339")]
    started_at: OffsetDateTime,
    steps_done: usize,
    step_count: usize,
    next_step: Option<&'static str>,
    last_by: Person,
    #[serde(with = "time::serde::rfc3339")]
    last_at: OffsetDateTime,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum RunbookRefusal {
    #[error("There is no runbook called {0}. Reload the Runbooks page.")]
    UnknownRunbook(String),
    #[error("Name what this run is about, such as the server, in up to 100 characters.")]
    NoSubject,
    #[error("Write why this is being done, in up to 500 characters.")]
    NoReason,
    #[error("This runbook run does not exist. Reload the Runbooks page.")]
    UnknownRun,
    #[error("Every step of this run is already marked done.")]
    AlreadyFinished,
}

impl RunbookRefusal {
    pub(crate) fn status(&self) -> (StatusCode, &'static str) {
        match self {
            Self::UnknownRunbook(_) | Self::NoSubject | Self::NoReason => {
                (StatusCode::UNPROCESSABLE_ENTITY, "invalid_run")
            }
            Self::UnknownRun => (StatusCode::NOT_FOUND, "unknown_run"),
            Self::AlreadyFinished => (StatusCode::CONFLICT, "run_finished"),
        }
    }
}

impl Runbook {
    pub(crate) fn step_count(&self) -> i16 {
        i16::try_from(self.steps.len()).unwrap_or(i16::MAX)
    }
}

fn find(id: &str) -> Option<&'static Runbook> {
    RUNBOOKS.iter().find(|runbook| runbook.id == id)
}

pub(crate) fn check(
    request: &NewRun,
) -> Result<(&'static Runbook, String, String), RunbookRefusal> {
    let runbook = find(&request.runbook)
        .ok_or_else(|| RunbookRefusal::UnknownRunbook(request.runbook.clone()))?;
    let subject = request.subject.trim();
    if subject.is_empty() || subject.chars().count() > LONGEST_SUBJECT {
        return Err(RunbookRefusal::NoSubject);
    }
    let reason = request.reason.trim();
    if reason.is_empty() || reason.chars().count() > LONGEST_REASON {
        return Err(RunbookRefusal::NoReason);
    }
    Ok((runbook, subject.to_owned(), reason.to_owned()))
}

pub(crate) fn view(row: RunRow, names: &Names) -> Option<RunView> {
    let runbook = find(&row.runbook)?;
    let steps_done = usize::try_from(row.steps_done).ok()?;
    Some(RunView {
        id: row.id,
        runbook: runbook.id,
        title: runbook.title,
        subject: row.subject,
        reason: row.reason,
        started_by: names.person(row.started_by),
        started_at: row.created_at,
        steps_done,
        step_count: runbook.steps.len(),
        next_step: runbook.steps.get(steps_done).copied(),
        last_by: names.person(row.updated_by),
        last_at: row.updated_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(runbook: &str, subject: &str, reason: &str) -> NewRun {
        NewRun {
            runbook: runbook.to_owned(),
            subject: subject.to_owned(),
            reason: reason.to_owned(),
        }
    }

    #[test]
    fn starts_a_known_runbook_with_a_subject_and_a_reason() {
        let checked = check(&request(
            "gpu_shares",
            " worker-1 ",
            "Researchers need 4 shares",
        ));

        assert_eq!(
            checked.map(|(runbook, subject, _)| (runbook.id, subject)),
            Ok(("gpu_shares", "worker-1".to_owned()))
        );
    }

    #[test]
    fn refuses_an_unknown_runbook_and_blank_fields() {
        assert_eq!(
            check(&request("reboot", "worker-1", "why")).err(),
            Some(RunbookRefusal::UnknownRunbook("reboot".to_owned()))
        );
        assert_eq!(
            check(&request("gpu_shares", "  ", "why")).err(),
            Some(RunbookRefusal::NoSubject)
        );
        assert_eq!(
            check(&request("data_folders", "Priya on worker-1", "")).err(),
            Some(RunbookRefusal::NoReason)
        );
    }
}

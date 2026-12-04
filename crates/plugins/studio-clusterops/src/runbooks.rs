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

pub(crate) const RUNBOOKS: [Runbook; 15] = [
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
        id: "first_sign_in",
        title: "Give a new person their first sign-in password",
        purpose: "The console never sets, shows or stores a password. This is how the first one reaches the person safely.",
        subject: "Person",
        steps: &[
            "In Rancher, open Users & Authentication, then Users, find the person and choose Edit Config.",
            "Type a temporary password in Rancher's own password box and keep Change password on next login ticked. Do not write the password in this console, a ticket, a chat or an email.",
            "Send the password to the person only through the approved secure channel, such as a password manager share or a face-to-face handover.",
            "Ask the person to sign in and choose their own password.",
            "Open Administration, People and check the person's Cluster access shows On.",
        ],
    },
    Runbook {
        id: "api_key",
        title: "Help a person create their access key",
        purpose: "An access key is the person's own password for the models and for fine-tuning. Administrators never create one for someone and never receive one.",
        subject: "Person",
        steps: &[
            "On Administration, People, check the person's Cluster access shows On. Turn it on there if it is off.",
            "Tell the person to sign in to Rancher, open the menu under their picture at the top right and choose Account & API Keys.",
            "They choose Create API Key, pick an expiry that suits the term, and copy the key straight away. Rancher shows it only once.",
            "They keep it private. It must never appear in a screenshot, a log, a chat or a command history, and nobody else needs it.",
            "When the person says it works, ask them to try one request to their model tier with the key.",
        ],
    },
    Runbook {
        id: "change_roles",
        title: "Change a role definition",
        purpose: "Role definitions are kept in the studio's role files. A mistake can lock everyone out of the models, so plan a quiet time and have a second person read the change.",
        subject: "Role",
        steps: &[
            "Do not use Rancher's own role editor. It empties the role. The roles are defined in two files, roletemplate.yaml and namespace-rbac.yaml, in the studio's cluster files.",
            "Open the cluster files on the control-plane server, copy the current file aside and write down what the role allows today.",
            "Change the role in the file and ask a second administrator to read the change.",
            "Apply the folder with kubectl apply -k rancher/auth/ and wait until it finishes without errors.",
            "Sign in as a test person and check what they can and cannot reach.",
            "Save the change in the cluster files so the next apply does not undo it.",
        ],
    },
    Runbook {
        id: "apply_auth",
        title: "Apply the sign-in settings for the models",
        purpose: "Turns on key checking for a model tier once the tier is healthy. Anyone without a valid key is refused afterwards.",
        subject: "Model tier",
        steps: &[
            "Check the tier's model is running and answers. Use Fix a problem to look at its programs.",
            "Tell the people who use the tier that a key will be needed and when it starts.",
            "Apply the settings with kubectl apply -k rancher/auth/ from the cluster files on the control-plane server.",
            "Check on Fix a problem that the inference-auth service is running.",
            "Test with a student key and a researcher key. Each must reach only its own tier.",
            "If everyone is refused, put back the previous files, apply again, and tell the administrator on call.",
        ],
    },
    Runbook {
        id: "start_session",
        title: "Start a fine-tuning session for a researcher",
        purpose: "Starts the researcher's session and creates their home folder the first time. A new session is refused when every GPU share is in use.",
        subject: "Researcher",
        steps: &[
            "On Administration, People, check the researcher has the Researcher role and Cluster access on.",
            "On Servers, check a GPU share is free on the researcher server. Models and sessions share the same GPU shares.",
            "On Fine-tuning sessions, check the researcher has no session running already.",
            "Open a shell in the finetune-ssh program and run: finetune_ssh.py render followed by the researcher's username. Read the result: image, GPU shares and memory.",
            "If it looks right, run: finetune_ssh.py start followed by the researcher's username.",
            "On Fine-tuning sessions, wait until the session shows Ready to connect.",
            "Give the researcher the connect instructions from that page. Never share a password.",
        ],
    },
    Runbook {
        id: "session_settings",
        title: "Restart a session with new settings",
        purpose: "A restart on the Fine-tuning sessions page keeps the old settings. Use this when the session must pick up changed CPU, memory or GPU share numbers.",
        subject: "Researcher",
        steps: &[
            "Ask the researcher to save their work. A restart loses anything unsaved.",
            "Change the numbers in the session template on Fine-tuning sessions, if that has not been done yet.",
            "In the finetune-ssh shell run finetune_ssh.py render followed by the researcher's username and check the new numbers.",
            "On Fine-tuning sessions, stop the researcher's session.",
            "In the finetune-ssh shell run finetune_ssh.py start followed by the researcher's username.",
            "Wait until the session shows Ready to connect and tell the researcher.",
        ],
    },
    Runbook {
        id: "add_model_storage",
        title: "Add storage for a new model engine",
        purpose: "Creates the volume and claim a new model engine reads its files from. When an engine of the tier already reads the shared models folder, Add a model, step Serve it, makes them for you; follow this only for the first engine of a tier or a volume with its own files.",
        subject: "Engine name",
        steps: &[
            "Choose the engine name. It is also the name of its storage claim. Check on Storage that no claim has that name.",
            "Student tier: 2 Ti shared by several readers. Researcher tier: 1 Ti for one reader. Both point at the shared models folder and are tied to the tier's own server.",
            "In the cluster files, copy the previous engine's volume file, change the name and the tier's server label. Never copy a server label from one tier to the other.",
            "Apply the file with kubectl apply -f.",
            "On Storage, check both the volume and its claim show Bound.",
            "Keep the file in the cluster files so the next apply does not undo it.",
        ],
    },
    Runbook {
        id: "remove_model_storage",
        title: "Remove a model's storage",
        purpose: "Only for a model being retired for good. The console refuses to delete shared model storage on purpose, because running models and many people depend on it.",
        subject: "Engine name",
        steps: &[
            "On Storage, check which engine uses the volume. Never do this while an engine still runs from it.",
            "Remove the model's engine first, following Model serving, and wait until its programs have stopped.",
            "Note the claim and volume names from Storage. The volume keeps its files on the server, so deleting the records does not erase the model files.",
            "Delete the claim, then the volume, with kubectl delete. Claim first.",
            "On Storage, check neither is listed any more. Move the engine's volume file out of the cluster files so the next apply does not bring it back.",
            "Erasing the model files themselves is a separate step on Model and dataset files.",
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
            "Apply the tier's volume files: the model volume, the cache volume and the embedder's model volume, as in the runbook Add storage for a new model engine. Each must show Bound on Storage. The model volume has the same name as the engine.",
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
        purpose: "Some Hugging Face models need an account token. The studio keeps it encrypted and hands it to the download helper through a cluster secret; it never appears in a command or on a page.",
        subject: "Model",
        steps: &[
            "Create a read-only access token on huggingface.co for the AI Lab account, and accept the licence of each gated model there.",
            "In Administration, Settings, Connections, open Hugging Face, paste the token and save. Press Check to see that Hugging Face accepts it.",
            "On Model files, choose Add a model, pick Hugging Face and download the gated model. Check folder sizes when it is done.",
        ],
    },
    Runbook {
        id: "copy_model",
        title: "Copy a model or dataset from your computer",
        purpose: "For files that are not on Hugging Face. Models are uploaded in the browser; datasets for the researcher server still go over SSH.",
        subject: "Folder and server",
        steps: &[
            "A model: on Model files, choose Add a model, pick Upload from this computer and choose the model's folder. The upload resumes if the page closes; then choose the tier, and the studio copies the files to every server of that tier.",
            "A dataset: pick a folder name with letters, digits, dots, dashes and underscores only, and copy it into the datasets folder on the researcher server with scp or rsync, signed in with your own account in the reva-data group.",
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
            "Decide whether to keep the model volume with the engine's name. To remove it, follow the runbook Remove a model's storage; its files stay on the server either way.",
            "If the model folder is no longer needed by any engine, delete it on the Model files page.",
        ],
    },
    Runbook {
        id: "volume_backup",
        title: "Back up a volume off the cluster and restore it",
        purpose: "A snapshot stays with its volume. A backup is a copy kept outside the cluster, for when the volume itself is lost.",
        subject: "Volume",
        steps: &[
            "On the Storage page, take a snapshot of the volume.",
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

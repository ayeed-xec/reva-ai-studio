use std::time::Duration;

use futures::StreamExt;
use serde::{Deserialize, Serialize};
use studio_auth::secret::SecretString;
use studio_plugin::{IdempotencyKey, Job, PluginState};
use tokio::time::Instant;
use uuid::Uuid;

use crate::domain::ModelState;
use crate::error::ModelsError;
use crate::files::hub::{HubError, Repository, Revision};
use crate::files::shelf::{ModelPath, Received};
use crate::service::{self, Desk, signed, unsigned};
use crate::store;

const BUDGET: Duration = Duration::from_secs(200);
const MAX_ROUNDS: i64 = 5_000;

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct DownloadJob {
    pub(crate) model: Uuid,
    pub(crate) round: i64,
}

impl Job for DownloadJob {
    const KIND: &'static str = "models.download";
}

pub(crate) async fn enqueue(
    state: &PluginState,
    model: Uuid,
    round: i64,
) -> Result<(), ModelsError> {
    let key = IdempotencyKey::new(format!("{model}:{round}"))
        .map_err(|error| ModelsError::Invalid(error.to_string()))?;
    state
        .jobs
        .enqueue(&DownloadJob { model, round }, &key)
        .await?;
    Ok(())
}

pub(crate) async fn run(
    state: &PluginState,
    desk: &Desk,
    job: DownloadJob,
) -> Result<(), ModelsError> {
    match fetch(state, desk, &job).await {
        Ok(()) => Ok(()),
        Err(error) if error.transient() => Err(error),
        Err(error) => {
            let problem = error.for_person();
            store::set_state(
                state.db.pool(),
                job.model,
                ModelState::Failed,
                Some(&problem),
                state.clock.now(),
            )
            .await?;
            service::record(
                state,
                job.model,
                None,
                None,
                "failed",
                &format!("The download stopped: {problem}"),
            )
            .await
        }
    }
}

fn received_error(error: Received) -> ModelsError {
    match error {
        Received::Interrupted(reason) => ModelsError::Hub(HubError::Unavailable(reason)),
        Received::WrongOffset { held } => ModelsError::Hub(HubError::Unavailable(format!(
            "the file on disk changed while downloading ({held} bytes)"
        ))),
        Received::TooLarge { expected } => ModelsError::Invalid(format!(
            "Hugging Face sent more than the {expected} bytes it listed for a file."
        )),
        Received::Io(error) => ModelsError::Files(error),
    }
}

async fn fetch(state: &PluginState, desk: &Desk, job: &DownloadJob) -> Result<(), ModelsError> {
    let pool = state.db.pool();
    let Some(entry) = store::entry(pool, job.model).await? else {
        return Ok(());
    };
    if entry.state != ModelState::Downloading {
        return Ok(());
    }
    if job.round > MAX_ROUNDS {
        return Err(ModelsError::Invalid(
            "The download did not finish after many tries.".to_owned(),
        ));
    }
    let (Some(repository), Some(revision)) = (
        entry.repository.as_deref().and_then(Repository::new),
        Revision::new(entry.revision.as_deref()),
    ) else {
        return Err(ModelsError::Invalid(
            "The model's Hugging Face name is not readable.".to_owned(),
        ));
    };
    let token = desk
        .secrets
        .read(&service::token_name(entry.owner_id))
        .await?;
    let token = token.as_ref().map(SecretString::expose);
    let deadline = Instant::now() + BUDGET;
    for file in store::files_of(pool, entry.id).await? {
        let Some(path) = ModelPath::new(&file.path) else {
            continue;
        };
        let target = service::target_of(desk, &entry, &path);
        let expected = unsigned(file.bytes);
        let held = desk.shelf.held(&target).await?;
        if held > expected {
            return Err(ModelsError::Invalid(format!(
                "{} is larger on disk than Hugging Face listed it.",
                file.path
            )));
        }
        if held == expected {
            store::set_received(pool, entry.id, &file.path, signed(held)).await?;
            continue;
        }
        if Instant::now() >= deadline {
            return enqueue(state, entry.id, job.round.saturating_add(1)).await;
        }
        let stream = desk
            .hub
            .fetch(&repository, &revision, &file.path, token, held)
            .await?
            .take_until(Box::pin(tokio::time::sleep_until(deadline)));
        let received = desk
            .shelf
            .append(&target, held, expected, stream)
            .await
            .map_err(received_error)?;
        store::set_received(pool, entry.id, &file.path, signed(received)).await?;
        if received < expected {
            return enqueue(state, entry.id, job.round.saturating_add(1)).await;
        }
    }
    service::inspect(state, desk, &entry).await
}

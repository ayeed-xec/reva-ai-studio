use std::sync::Arc;

use futures::TryStreamExt;
use serde::Serialize;
use studio_plugin::{Caller, PluginState};
use studio_ports::blobs::{BlobKey, BlobStore};
use studio_ports::inference::{
    ChatMessage, ChatRequest, InferenceBackend, ModelKind, Role, StreamEvent, Thinking, Tier,
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{LabId, VersionNumber};
use crate::error::LabError;
use crate::experiments::store;
use crate::experiments::{
    self, CHECKS_FILE, ExperimentRow, Private, SOLUTION_FILE, draft_key, editable, notebook_of,
};

pub(crate) type Drafter = Option<Arc<dyn InferenceBackend>>;

const MAX_TOKENS: u32 = 2048;

const INSTRUCTIONS: &str = "You help a university mentor prepare a programming lab experiment. \
Write a reference solution in Python and hidden checks for it. Reply with exactly two fenced \
code blocks and nothing else: first ```python with the solution, then ```python with the checks. \
The checks are Python functions named check_<what_it_checks>(namespace, points=N) that read the \
names the solution defines from the namespace dict and raise AssertionError with a short reason \
when something is wrong.";

#[derive(Serialize)]
pub struct DraftBody {
    pub solution: String,
    pub checks: String,
    #[serde(with = "time::serde::rfc3339")]
    pub drafted_at: OffsetDateTime,
}

fn prompt(row: &ExperimentRow) -> String {
    format!(
        "Experiment: {}\nAim: {}\nInstructions or pseudocode:\n{}\nRequired function and result names: {}\nRuns on: {}\nMinutes for students: {}\nDataset: {}",
        row.title,
        row.aim,
        row.instructions,
        row.required_names.0.join(", "),
        row.device,
        row.minutes,
        row.dataset_id.as_deref().unwrap_or("none"),
    )
}

pub(crate) fn code_blocks(answer: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    for line in answer.lines() {
        if line.trim_start().starts_with("```") {
            match current.take() {
                Some(block) => blocks.push(block),
                None => current = Some(String::new()),
            }
        } else if let Some(block) = current.as_mut() {
            block.push_str(line);
            block.push('\n');
        }
    }
    blocks
}

async fn ask(
    inference: &dyn InferenceBackend,
    user: Uuid,
    question: String,
) -> Result<String, LabError> {
    let failed = |error: &dyn std::fmt::Display| LabError::DraftFailed(error.to_string());
    let model = inference
        .models(Tier::Researcher)
        .await
        .map_err(|error| failed(&error))?
        .into_iter()
        .find(|model| model.kind == ModelKind::Chat)
        .ok_or_else(|| LabError::DraftFailed("no chat model is configured".to_owned()))?;
    let stream = inference
        .chat(
            Tier::Researcher,
            ChatRequest {
                model: model.id,
                messages: vec![
                    ChatMessage {
                        role: Role::System,
                        content: INSTRUCTIONS.to_owned(),
                        images: Vec::new(),
                    },
                    ChatMessage {
                        role: Role::User,
                        content: question,
                        images: Vec::new(),
                    },
                ],
                max_tokens: MAX_TOKENS.try_into().map_err(|_| {
                    LabError::DraftFailed("the answer length is not valid".to_owned())
                })?,
                thinking: Thinking::ModelDefault,
                user: Some(user),
            },
        )
        .await
        .map_err(|error| failed(&error))?;
    let events: Vec<StreamEvent> = stream.try_collect().await.map_err(|error| failed(&error))?;
    Ok(events
        .into_iter()
        .filter_map(|event| match event {
            StreamEvent::Token(text) => Some(text),
            StreamEvent::Finished(_) => None,
        })
        .collect())
}

async fn experiment(
    connection: &mut sqlx::PgConnection,
    lab: LabId,
    version: i32,
    id: Uuid,
) -> Result<ExperimentRow, LabError> {
    experiments::find(connection, lab, version, id).await
}

fn text_of(bytes: &[u8]) -> String {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return String::from_utf8_lossy(bytes).into_owned();
    };
    value["cells"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|cell| match &cell["source"] {
            serde_json::Value::String(text) => Some(text.clone()),
            serde_json::Value::Array(lines) => Some(
                lines
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<String>(),
            ),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub async fn draft(
    state: &PluginState,
    blobs: &dyn BlobStore,
    inference: Option<&dyn InferenceBackend>,
    caller: &Caller,
    path: (LabId, VersionNumber),
    id: Uuid,
) -> Result<DraftBody, LabError> {
    let inference = inference.ok_or(LabError::DraftingOff)?;
    let question = {
        let mut connection = state.db.pool().acquire().await?;
        let editing = editable(&mut connection, caller, path).await?;
        prompt(&experiment(&mut connection, editing.lab, editing.version, id).await?)
    };
    let answer = ask(inference, caller.user().as_uuid(), question).await?;
    let mut blocks = code_blocks(&answer).into_iter();
    let (Some(solution), Some(checks)) = (blocks.next(), blocks.next()) else {
        return Err(LabError::DraftFailed(
            "the answer did not hold a solution and checks".to_owned(),
        ));
    };
    let mut tx = state.db.pool().begin().await?;
    let editing = editable(&mut tx, caller, path).await?;
    experiment(&mut tx, editing.lab, editing.version, id).await?;
    let draft = Uuid::now_v7();
    let solution_key = draft_key(editing.lab, id, draft, SOLUTION_FILE)?;
    let checks_key = draft_key(editing.lab, id, draft, CHECKS_FILE)?;
    blobs.put(&solution_key, notebook_of(&solution)).await?;
    blobs.put(&checks_key, checks.clone().into_bytes()).await?;
    let now = state.clock.now();
    let replaced = store::draft(&mut *tx, id).await?;
    store::save_draft(
        &mut *tx,
        id,
        (solution_key.as_str(), checks_key.as_str()),
        caller.user().as_uuid(),
        now,
    )
    .await?;
    tx.commit().await?;
    if let Some((old_solution, old_checks, _)) = replaced {
        forget(blobs, [old_solution, old_checks]).await;
    }
    Ok(DraftBody {
        solution,
        checks,
        drafted_at: now,
    })
}

pub async fn review(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    path: (LabId, VersionNumber),
    id: Uuid,
) -> Result<DraftBody, LabError> {
    let mut connection = state.db.pool().acquire().await?;
    let editing = editable(&mut connection, caller, path).await?;
    experiment(&mut connection, editing.lab, editing.version, id).await?;
    let (solution, checks, drafted_at) = store::draft(&mut *connection, id)
        .await?
        .ok_or(LabError::NoDraft)?;
    Ok(DraftBody {
        solution: text_of(&blobs.get(&BlobKey::new(solution)?).await?),
        checks: String::from_utf8_lossy(&blobs.get(&BlobKey::new(checks)?).await?).into_owned(),
        drafted_at,
    })
}

async fn forget(blobs: &dyn BlobStore, keys: [String; 2]) {
    for key in keys {
        if let Ok(key) = BlobKey::new(key)
            && let Err(error) = blobs.delete(&key).await
        {
            tracing::warn!(%error, "an old AI draft file could not be removed");
        }
    }
}

pub async fn decide(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    path: (LabId, VersionNumber),
    id: Uuid,
    accept: bool,
) -> Result<(), LabError> {
    let mut tx = state.db.pool().begin().await?;
    let editing = editable(&mut tx, caller, path).await?;
    experiment(&mut tx, editing.lab, editing.version, id).await?;
    let (solution, checks, _) = store::draft(&mut *tx, id).await?.ok_or(LabError::NoDraft)?;
    store::drop_draft(&mut *tx, id).await?;
    if accept {
        for (kind, key) in [
            (Private::Solution, solution.clone()),
            (Private::Checks, checks.clone()),
        ] {
            let bytes = blobs.get(&BlobKey::new(key)?).await?;
            let target = experiments::blob_key(editing.lab, id, kind.file())?;
            blobs.delete(&target).await?;
            blobs.put(&target, bytes).await?;
            experiments::set_key(&mut *tx, id, kind, &target, state.clock.now()).await?;
        }
    }
    tx.commit().await?;
    forget(blobs, [solution, checks]).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::code_blocks;

    #[test]
    fn the_solution_and_checks_are_read_from_the_two_code_blocks() {
        let answer = "Here you go\n```python\nanswer = 42\n```\n```python\ndef check_answer(ns, points=2):\n    assert ns['answer'] == 42\n```\n";

        let blocks = code_blocks(answer);

        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0], "answer = 42\n");
        assert!(blocks[1].starts_with("def check_answer"));
    }
}

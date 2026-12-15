use std::sync::Arc;

use futures::TryStreamExt;
use serde::Serialize;
use studio_plugin::{Caller, PluginState};
use studio_ports::blobs::{BlobKey, BlobStore};
use studio_ports::inference::{
    ChatMessage, ChatRequest, InferenceBackend, ModelKind, Role, StreamEvent, Tier,
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{LabId, VersionNumber};
use crate::error::LabError;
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

async fn ask(inference: &dyn InferenceBackend, question: String) -> Result<String, LabError> {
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

async fn draft_row(
    connection: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<Option<(String, String, OffsetDateTime)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT solution_key, checks_key, drafted_at FROM labs_experiment_drafts \
         WHERE experiment_id = $1",
    )
    .bind(id)
    .fetch_optional(connection)
    .await
}

async fn experiment(
    connection: &mut sqlx::PgConnection,
    lab: LabId,
    version: i32,
    id: Uuid,
) -> Result<ExperimentRow, LabError> {
    experiments::of_version(connection, lab, version)
        .await?
        .into_iter()
        .find(|row| row.id == id)
        .ok_or(LabError::ExperimentNotFound)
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
    let answer = ask(inference, question).await?;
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
    sqlx::query(
        "INSERT INTO labs_experiment_drafts (experiment_id, solution_key, checks_key, drafted_by, drafted_at) \
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (experiment_id) DO UPDATE \
         SET solution_key = $2, checks_key = $3, drafted_by = $4, drafted_at = $5",
    )
    .bind(id)
    .bind(solution_key.as_str())
    .bind(checks_key.as_str())
    .bind(caller.user().as_uuid())
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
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
    let (solution, checks, drafted_at) = draft_row(&mut connection, id)
        .await?
        .ok_or(LabError::NoDraft)?;
    Ok(DraftBody {
        solution: text_of(&blobs.get(&BlobKey::new(solution)?).await?),
        checks: String::from_utf8_lossy(&blobs.get(&BlobKey::new(checks)?).await?).into_owned(),
        drafted_at,
    })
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
    let (solution, checks, _) = draft_row(&mut tx, id).await?.ok_or(LabError::NoDraft)?;
    sqlx::query("DELETE FROM labs_experiment_drafts WHERE experiment_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if accept {
        for (kind, key) in [(Private::Solution, solution), (Private::Checks, checks)] {
            let bytes = blobs.get(&BlobKey::new(key)?).await?;
            let target = experiments::blob_key(editing.lab, id, kind.file())?;
            blobs.delete(&target).await?;
            blobs.put(&target, bytes).await?;
            sqlx::query(&format!(
                "UPDATE labs_experiments SET {} = $2, updated_at = $3 WHERE id = $1",
                match kind {
                    Private::Solution => "solution_key",
                    Private::Checks => "checks_key",
                }
            ))
            .bind(id)
            .bind(target.as_str())
            .bind(state.clock.now())
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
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

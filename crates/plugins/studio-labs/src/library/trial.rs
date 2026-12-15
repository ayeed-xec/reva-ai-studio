use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use studio_db::jobs::{JobId, NewJob};
use studio_plugin::{Caller, Job, JobHandler, PluginState};
use studio_ports::blobs::{BlobKey, BlobStore};
use studio_ports::grading::{CheckResult, GradingOutcome, GradingRun, GradingRunner, TimeLimit};
use time::OffsetDateTime;
use uuid::Uuid;

use super::bundle as library_bundle;
use super::history::{may_edit, people};
use super::http::Failure;
use super::manifest::Status;
use super::service::{LibraryError, lab_manifest, library_key, version_number, visible_version};
use super::store::{NewTrial, TrialRow, find_trial, insert_trial, record_trial, trials_of_lab};
use crate::access::Need;
use crate::bundle;
use crate::domain::{CHECKS, FileName, LabId, NOTEBOOK, SOLUTION, for_students};
use crate::error::LabError;
use crate::http::{Files, version_path};
use crate::service::reached_lab;
use crate::store;

pub const TIME_LIMIT_SECONDS: u32 = 120;
const OUTPUT_LIMIT: usize = 4000;

pub(crate) type Grader = Option<Arc<dyn GradingRunner>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "labs_trial_outcome", rename_all = "snake_case")]
pub enum Outcome {
    Checked,
    TimedOut,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    pub points: u32,
    pub passed: bool,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellOutput {
    pub source: String,
    pub text: String,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentResult {
    pub experiment_id: Uuid,
    pub title: String,
    pub outcome: Outcome,
    pub seconds: Option<u32>,
    pub peak_memory_mb: Option<u32>,
    pub checks: Vec<Check>,
    pub reason: Option<String>,
}

pub fn folder(id: Uuid) -> String {
    format!("trials/{id}/files")
}

#[derive(Serialize, Deserialize)]
pub struct RunTrial {
    pub trial: Uuid,
}

impl Job for RunTrial {
    const KIND: &'static str = "labs.run_trial";
}

async fn start(state: &PluginState, trial: NewTrial<'_>) -> Result<(), LibraryError> {
    let payload = serde_json::to_value(RunTrial { trial: trial.id })
        .map_err(|_| LabError::StoredValue("job payload"))?;
    let key = trial.id.to_string();
    let mut tx = state.db.pool().begin().await?;
    insert_trial(&mut *tx, &trial).await?;
    studio_db::store::enqueue_job(
        &mut *tx,
        &NewJob {
            id: JobId::generate(),
            kind: RunTrial::KIND,
            idempotency_key: &key,
            payload: &payload,
            max_attempts: RunTrial::MAX_ATTEMPTS,
            run_at: trial.started_at,
        },
    )
    .await
    .map_err(|_| LabError::StoredValue("job"))?;
    tx.commit().await?;
    Ok(())
}

async fn put(
    blobs: &dyn BlobStore,
    id: Uuid,
    name: &str,
    bytes: Vec<u8>,
) -> Result<(), LibraryError> {
    blobs
        .put(&BlobKey::new(format!("{}/{name}", folder(id)))?, bytes)
        .await?;
    Ok(())
}

pub async fn try_library_lab(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    (library_id, version): (&str, u32),
) -> Result<Uuid, LibraryError> {
    if !may_edit(caller) {
        return Err(LibraryError::CannotEdit);
    }
    let row = visible_version(state, caller, library_id, version).await?;
    let manifest = &row.manifest.0;
    if row.status == Status::Planned {
        return Err(LibraryError::Planned(manifest.id.clone()));
    }
    let id = Uuid::new_v4();
    let starter = blobs
        .get(&library_key(
            &row.library_id,
            row.version,
            library_bundle::STARTER,
        )?)
        .await?;
    put(blobs, id, NOTEBOOK, starter).await?;
    let present = |sha: &Option<String>, name| {
        sha.as_ref()
            .map(|_| library_key(&row.library_id, row.version, name).map(|key| key.to_string()))
            .transpose()
    };
    let runtime = lab_manifest(manifest.track)?.runtime;
    start(
        state,
        NewTrial {
            id,
            library: Some((&row.library_id, row.version)),
            lab: None,
            slug: &row.library_id,
            title: &manifest.title,
            runtime: runtime.kind(),
            memory_mb: memory(runtime.memory_mb())?,
            solution_key: present(&row.solution_sha256, library_bundle::SOLUTION)?,
            checks_key: present(&row.checks_sha256, library_bundle::CHECKS)?,
            run_by: caller.user().as_uuid(),
            started_at: state.clock.now(),
        },
    )
    .await?;
    Ok(id)
}

fn memory(memory_mb: Option<u32>) -> Result<Option<i32>, LabError> {
    memory_mb
        .map(|memory| i32::try_from(memory).map_err(|_| LabError::StoredValue("memory_mb")))
        .transpose()
}

pub async fn try_lab_version(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    (lab, number): (LabId, crate::domain::VersionNumber),
) -> Result<Uuid, LibraryError> {
    let mut connection = state.db.pool().acquire().await?;
    let lab = reached_lab(&mut connection, caller, lab, Need::Edit).await?;
    let version = store::versions(&mut *connection, lab.id)
        .await?
        .into_iter()
        .find(|version| version.number == number)
        .ok_or(LabError::VersionNotFound(number.get()))?;
    drop(connection);
    let id = Uuid::new_v4();
    let files = bundle::files(blobs, lab.id, number).await?;
    for name in files.iter().filter(|name| for_students(name)) {
        put(
            blobs,
            id,
            name.as_str(),
            bundle::read(blobs, lab.id, number, name).await?,
        )
        .await?;
    }
    let present = |name: &str| -> Result<Option<String>, LibraryError> {
        let name = FileName::parse(name).map_err(LabError::from)?;
        Ok(files
            .contains(&name)
            .then(|| bundle::file_key(lab.id, number, &name))
            .transpose()?
            .map(|key| key.to_string()))
    };
    let runtime = version.manifest.runtime;
    start(
        state,
        NewTrial {
            id,
            library: None,
            lab: Some((
                lab.id,
                i32::try_from(number.get()).map_err(|_| LabError::StoredValue("version"))?,
            )),
            slug: &lab.slug.to_string(),
            title: &lab.title.to_string(),
            runtime: runtime.kind(),
            memory_mb: memory(runtime.memory_mb())?,
            solution_key: present(SOLUTION)?,
            checks_key: present(CHECKS)?,
            run_by: caller.user().as_uuid(),
            started_at: state.clock.now(),
        },
    )
    .await?;
    Ok(id)
}

pub struct Finished {
    pub outcome: Outcome,
    pub checks: Vec<Check>,
    pub reason: Option<String>,
    pub output: Vec<CellOutput>,
    pub experiments: Vec<ExperimentResult>,
}

fn stopped(reason: &str) -> Finished {
    Finished {
        outcome: Outcome::Stopped,
        checks: Vec::new(),
        reason: Some(reason.to_owned()),
        output: Vec::new(),
        experiments: Vec::new(),
    }
}

pub fn cleared(notebook: &[u8]) -> Option<Vec<u8>> {
    let mut notebook: Value = serde_json::from_slice(notebook).ok()?;
    for cell in notebook.get_mut("cells")?.as_array_mut()? {
        if cell.get("cell_type").and_then(Value::as_str) == Some("code") {
            let cell = cell.as_object_mut()?;
            cell.insert("outputs".to_owned(), Value::Array(Vec::new()));
            cell.insert("execution_count".to_owned(), Value::Null);
        }
    }
    serde_json::to_vec(&notebook).ok()
}

fn text_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(lines)) => lines.iter().filter_map(Value::as_str).collect(),
        _ => String::new(),
    }
}

fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            plain.push(c);
        }
    }
    plain
}

fn clipped(text: &str) -> String {
    match text.char_indices().nth(OUTPUT_LIMIT) {
        Some((end, _)) => format!("{}\n…", &text[..end]),
        None => text.to_owned(),
    }
}

pub fn cell_outputs(executed: &[u8]) -> Vec<CellOutput> {
    let Ok(notebook) = serde_json::from_slice::<Value>(executed) else {
        return Vec::new();
    };
    let cells = notebook.get("cells").and_then(Value::as_array).cloned();
    cells
        .unwrap_or_default()
        .iter()
        .filter(|cell| cell.get("cell_type").and_then(Value::as_str) == Some("code"))
        .map(|cell| {
            let mut output = CellOutput {
                source: clipped(&text_of(cell.get("source"))),
                ..CellOutput::default()
            };
            let outputs = cell.get("outputs").and_then(Value::as_array).cloned();
            for item in outputs.unwrap_or_default() {
                match item.get("output_type").and_then(Value::as_str) {
                    Some("stream") => output.text.push_str(&text_of(item.get("text"))),
                    Some("execute_result" | "display_data") => {
                        let text =
                            text_of(item.get("data").and_then(|data| data.get("text/plain")));
                        if !text.is_empty() {
                            output.text.push_str(&text);
                            output.text.push('\n');
                        }
                    }
                    Some("error") => {
                        let traceback = item
                            .get("traceback")
                            .and_then(Value::as_array)
                            .map(|lines| {
                                lines
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .collect::<Vec<_>>()
                                    .join("\n")
                            })
                            .unwrap_or_default();
                        output.error.push_str(&plain(&traceback));
                    }
                    _ => {}
                }
            }
            output.text = clipped(&plain(&output.text));
            output.error = clipped(&output.error);
            output
        })
        .collect()
}

fn finished(outcome: &GradingOutcome) -> Finished {
    let output = outcome.executed().map(cell_outputs).unwrap_or_default();
    match outcome {
        GradingOutcome::Checked { checks, .. } => Finished {
            outcome: Outcome::Checked,
            checks: checks.iter().map(check).collect(),
            reason: None,
            output,
            experiments: Vec::new(),
        },
        GradingOutcome::TimedOut { .. } => Finished {
            outcome: Outcome::TimedOut,
            checks: Vec::new(),
            reason: Some(format!(
                "The solution was still running after {TIME_LIMIT_SECONDS} seconds, the limit students get. Make it finish sooner."
            )),
            output,
            experiments: Vec::new(),
        },
        GradingOutcome::Stopped { reason, .. } => Finished {
            outcome: Outcome::Stopped,
            checks: Vec::new(),
            reason: Some(reason.clone()),
            output,
            experiments: Vec::new(),
        },
    }
}

fn check(result: &CheckResult) -> Check {
    Check {
        name: result.name.clone(),
        points: result.points,
        passed: result.passed,
        message: result.message.clone(),
    }
}

async fn graded(
    blobs: &dyn BlobStore,
    grader: Option<&dyn GradingRunner>,
    row: &TrialRow,
) -> Result<Finished, String> {
    let (Some(grader), Some(solution), Some(checks)) = (
        grader,
        row.solution_key.as_deref(),
        row.checks_key.as_deref(),
    ) else {
        return Ok(stopped(match (grader, &row.solution_key) {
            (None, _) => {
                "Grading is not turned on for this studio, so the hidden checks could not run. Ask the AI Lab administrators to set up [grading]."
            }
            (_, None) => {
                "This lab has no solution.ipynb, so there is nothing to run the hidden checks against."
            }
            _ => "This lab has no checks.py, so there are no hidden checks to run.",
        }));
    };
    let read = |key: &str| {
        let key = BlobKey::new(key.to_owned()).map_err(|error| error.to_string());
        async move { blobs.get(&key?).await.map_err(|error| error.to_string()) }
    };
    let Some(notebook) = cleared(&read(solution).await?) else {
        return Ok(stopped(
            "solution.ipynb is not a Jupyter notebook. Save it again from Jupyter and try again.",
        ));
    };
    let run = GradingRun {
        notebook,
        checks: read(checks).await?,
        time_limit: TimeLimit::from_seconds(TIME_LIMIT_SECONDS)
            .map_err(|error| error.to_string())?,
    };
    Ok(match grader.grade(&run).await {
        Ok(outcome) => finished(&outcome),
        Err(error) => stopped(&format!("{error}. Run the trial again.")),
    })
}

pub async fn run(
    state: &PluginState,
    blobs: &dyn BlobStore,
    grader: Option<&dyn GradingRunner>,
    id: Uuid,
) -> Result<(), String> {
    let pool = state.db.pool();
    let Some(row) = find_trial(pool, id)
        .await
        .map_err(|error| error.to_string())?
    else {
        return Ok(());
    };
    if row.outcome.is_some() {
        return Ok(());
    }
    let experiments = match (row.lab_id, row.lab_version) {
        (Some(lab), Some(version)) => {
            crate::experiments::of_version(pool, LabId::from_uuid(lab), version)
                .await
                .map_err(|error| error.to_string())?
        }
        _ => Vec::new(),
    };
    let finished = if experiments.is_empty() {
        graded(blobs, grader, &row).await?
    } else {
        let finished = per_experiment(blobs, grader, &experiments).await?;
        let now = state.clock.now();
        for (experiment, result) in experiments.iter().zip(&finished.experiments) {
            if let Some(seconds) = result.seconds {
                crate::experiments::record_measurement(
                    pool,
                    experiment.id,
                    seconds,
                    result.peak_memory_mb,
                    now,
                )
                .await
                .map_err(|error| error.to_string())?;
            }
        }
        finished
    };
    record_trial(pool, id, &finished, state.clock.now())
        .await
        .map_err(|error| error.to_string())
}

async fn experiment_result(
    blobs: &dyn BlobStore,
    grader: &dyn GradingRunner,
    experiment: &crate::experiments::ExperimentRow,
) -> Result<ExperimentResult, String> {
    let mut result = ExperimentResult {
        experiment_id: experiment.id,
        title: experiment.title.clone(),
        outcome: Outcome::Stopped,
        seconds: None,
        peak_memory_mb: None,
        checks: Vec::new(),
        reason: None,
    };
    let (Some(solution), Some(checks)) = (&experiment.solution_key, &experiment.checks_key) else {
        result.reason = Some(
            "This experiment has no solution or no checks yet, so it could not be run.".to_owned(),
        );
        return Ok(result);
    };
    let read = |key: &str| {
        let key = BlobKey::new(key.to_owned()).map_err(|error| error.to_string());
        async move { blobs.get(&key?).await.map_err(|error| error.to_string()) }
    };
    let Some(notebook) = cleared(&read(solution).await?) else {
        result.reason = Some("The solution is not a Jupyter notebook.".to_owned());
        return Ok(result);
    };
    let run = GradingRun {
        notebook,
        checks: read(checks).await?,
        time_limit: TimeLimit::from_seconds(TIME_LIMIT_SECONDS)
            .map_err(|error| error.to_string())?,
    };
    match grader.grade_measured(&run).await {
        Ok(measured) => {
            let finished = finished(&measured.outcome);
            result.outcome = finished.outcome;
            result.checks = finished.checks;
            result.reason = finished.reason;
            result.seconds = Some(measured.seconds);
            result.peak_memory_mb = measured.peak_memory_mb;
        }
        Err(error) => result.reason = Some(format!("{error}. Run the trial again.")),
    }
    Ok(result)
}

async fn per_experiment(
    blobs: &dyn BlobStore,
    grader: Option<&dyn GradingRunner>,
    experiments: &[crate::experiments::ExperimentRow],
) -> Result<Finished, String> {
    let Some(grader) = grader else {
        return Ok(stopped(
            "Grading is not turned on for this studio, so the experiments could not run. Ask the AI Lab administrators to set up [grading].",
        ));
    };
    let mut results = Vec::new();
    for experiment in experiments {
        results.push(experiment_result(blobs, grader, experiment).await?);
    }
    let failed = results
        .iter()
        .find(|result| result.outcome != Outcome::Checked);
    Ok(Finished {
        outcome: failed.map_or(Outcome::Checked, |result| result.outcome),
        checks: results
            .iter()
            .flat_map(|result| {
                result.checks.iter().map(|check| Check {
                    name: format!("{}: {}", result.title, check.name),
                    ..check.clone()
                })
            })
            .collect(),
        reason: failed.map(|result| {
            format!(
                "{}: {}",
                result.title,
                result.reason.clone().unwrap_or_default()
            )
        }),
        output: Vec::new(),
        experiments: results,
    })
}

pub(crate) fn handlers(files: &Files, grader: &Grader) -> Vec<JobHandler> {
    let files = Arc::clone(files);
    let grader = grader.clone();
    vec![JobHandler::new(move |job: RunTrial, state| {
        let files = Arc::clone(&files);
        let grader = grader.clone();
        async move { run(&state, files.as_ref(), grader.as_deref(), job.trial).await }
    })]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrialState {
    Running,
    Checked,
    TimedOut,
    Stopped,
}

#[derive(Serialize)]
pub(crate) struct TrialBody {
    id: Uuid,
    version: u32,
    notebook_path: String,
    state: TrialState,
    checks: Vec<Check>,
    points_earned: u32,
    points_possible: u32,
    reason: Option<String>,
    output: Vec<CellOutput>,
    experiments: Vec<ExperimentResult>,
    #[serde(with = "time::serde::rfc3339")]
    started_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    finished_at: Option<OffsetDateTime>,
}

pub(crate) fn state_of(outcome: Option<Outcome>) -> TrialState {
    match outcome {
        None => TrialState::Running,
        Some(Outcome::Checked) => TrialState::Checked,
        Some(Outcome::TimedOut) => TrialState::TimedOut,
        Some(Outcome::Stopped) => TrialState::Stopped,
    }
}

fn body(row: TrialRow) -> Result<TrialBody, LibraryError> {
    let version = row.library_version.or(row.lab_version).unwrap_or_default();
    let checks = row.checks.0;
    Ok(TrialBody {
        id: row.id,
        version: version_number(version)?,
        notebook_path: format!("/notebooks/{}", row.id),
        state: state_of(row.outcome),
        points_earned: checks
            .iter()
            .filter(|check| check.passed)
            .map(|check| check.points)
            .sum(),
        points_possible: checks.iter().map(|check| check.points).sum(),
        checks,
        reason: row.reason,
        output: row.output.0,
        experiments: row.experiment_results.0,
        started_at: row.started_at,
        finished_at: row.finished_at,
    })
}

async fn own(state: &PluginState, caller: &Caller, id: Uuid) -> Result<TrialRow, LibraryError> {
    find_trial(state.db.pool(), id)
        .await?
        .filter(|row| row.run_by == caller.user().as_uuid())
        .ok_or(LibraryError::TrialNotFound)
}

pub(crate) async fn start_library(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path((id, version)): Path<(String, u32)>,
) -> Result<(StatusCode, Json<TrialBody>), Failure> {
    let trial = try_library_lab(&state, files.as_ref(), &caller, (&id, version)).await?;
    Ok((
        StatusCode::CREATED,
        Json(body(own(&state, &caller, trial).await?)?),
    ))
}

pub(crate) async fn library_trial(
    State(state): State<PluginState>,
    caller: Caller,
    Path((id, trial)): Path<(String, Uuid)>,
) -> Result<Json<TrialBody>, Failure> {
    let row = own(&state, &caller, trial).await?;
    if row.library_id.as_deref() != Some(id.as_str()) {
        return Err(LibraryError::TrialNotFound.into());
    }
    Ok(Json(body(row)?))
}

pub(crate) async fn start_lab(
    State(state): State<PluginState>,
    Extension(files): Extension<Files>,
    caller: Caller,
    Path((lab, version)): Path<(LabId, u32)>,
) -> Result<(StatusCode, Json<TrialBody>), Failure> {
    let version = version_path((lab, version))
        .map_err(|_| LibraryError::from(LabError::VersionNotFound(version)))?;
    let trial = try_lab_version(&state, files.as_ref(), &caller, version).await?;
    Ok((
        StatusCode::CREATED,
        Json(body(own(&state, &caller, trial).await?)?),
    ))
}

pub(crate) async fn lab_trial(
    State(state): State<PluginState>,
    caller: Caller,
    Path((lab, _version, trial)): Path<(LabId, u32, Uuid)>,
) -> Result<Json<TrialBody>, Failure> {
    let row = own(&state, &caller, trial).await?;
    if row.lab_id != Some(lab.as_uuid()) {
        return Err(LibraryError::TrialNotFound.into());
    }
    Ok(Json(body(row)?))
}

#[derive(Serialize)]
pub(crate) struct TrialEntry {
    version: u32,
    by: Option<String>,
    state: TrialState,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
}

pub(crate) async fn lab_entries(
    state: &PluginState,
    lab: LabId,
) -> Result<Vec<TrialEntry>, LabError> {
    let rows = trials_of_lab(state.db.pool(), lab).await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let people = people(state).await.map_err(|error| match error {
        LibraryError::Lab(error) => error,
        _ => LabError::StoredValue("users"),
    })?;
    let mut entries = Vec::new();
    for row in rows.into_iter().rev() {
        entries.push(TrialEntry {
            version: store::read_number(row.lab_version.unwrap_or_default(), "lab_version")?,
            by: people.get(&row.run_by).map(|person| person.name.clone()),
            state: state_of(row.outcome),
            at: row.started_at,
        });
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{cell_outputs, cleared};

    #[test]
    fn a_solution_is_run_without_the_outputs_it_was_saved_with() {
        let saved = json!({
            "nbformat": 4, "nbformat_minor": 5, "metadata": {},
            "cells": [
                {"cell_type": "markdown", "source": "# Plan", "metadata": {}},
                {"cell_type": "code", "source": "print(1)", "metadata": {}, "execution_count": 3,
                 "outputs": [{"output_type": "stream", "name": "stdout", "text": "1\n"}]}
            ]
        });
        let bytes = cleared(saved.to_string().as_bytes()).unwrap_or_default();
        let cleared: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();

        assert_eq!(cleared["cells"][1]["outputs"], json!([]));
        assert_eq!(cleared["cells"][1]["execution_count"], json!(null));
        assert_eq!(cleared["cells"][0]["source"], json!("# Plan"));
        assert!(super::cleared(b"not a notebook").is_none());
    }

    #[test]
    fn printed_text_results_and_errors_are_shown_per_code_cell() {
        let executed = json!({
            "cells": [
                {"cell_type": "code", "source": ["x = 2\n", "print(x)"], "outputs": [
                    {"output_type": "stream", "name": "stdout", "text": ["2\n"]},
                    {"output_type": "execute_result", "data": {"text/plain": "4", "image/png": "AAAA"}}
                ]},
                {"cell_type": "markdown", "source": "notes"},
                {"cell_type": "code", "source": "1/0", "outputs": [
                    {"output_type": "error", "ename": "ZeroDivisionError", "evalue": "division by zero",
                     "traceback": ["\u{1b}[0;31mZeroDivisionError\u{1b}[0m", "division by zero"]}
                ]}
            ]
        });

        let cells = cell_outputs(executed.to_string().as_bytes());

        assert_eq!(cells.len(), 2);
        assert_eq!(cells[0].source, "x = 2\nprint(x)");
        assert_eq!(cells[0].text, "2\n4\n");
        assert_eq!(cells[1].error, "ZeroDivisionError\ndivision by zero");
        assert_eq!(cell_outputs(b"{}"), Vec::new());
    }
}

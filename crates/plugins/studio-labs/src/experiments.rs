use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::types::Json;
use sqlx::{FromRow, PgConnection, PgExecutor};
use studio_planner::capacity as planner;
use studio_planner::contract::{AiHelp, Device};
use studio_planner::settings::{PlannerSettings, SETTINGS_NAME};
use studio_plugin::{Caller, PluginState};
use studio_ports::blobs::{BlobError, BlobKey, BlobStore};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::access::Need;
use crate::domain::{Invalid, LabId, VersionNumber};
use crate::error::LabError;
use crate::service::reached_lab;
use crate::store::{self, stored_number};

pub const SOLUTION_FILE: &str = "solution.ipynb";
pub const CHECKS_FILE: &str = "checks.py";
const MAX_NAMES: usize = 20;
const MAX_TEXT: usize = 20_000;

#[derive(Clone, Debug, Deserialize)]
pub struct ExperimentFields {
    pub title: String,
    #[serde(default)]
    pub aim: String,
    #[serde(default)]
    pub instructions: String,
    #[serde(default)]
    pub required_names: Vec<String>,
    pub device: Device,
    pub minutes: u32,
    #[serde(default)]
    pub dataset_id: Option<String>,
    #[serde(default)]
    pub marks: u32,
    #[serde(default)]
    pub ai_help: AiHelp,
}

#[derive(Clone, Debug, FromRow)]
pub(crate) struct ExperimentRow {
    pub id: Uuid,
    pub position: i32,
    pub title: String,
    pub aim: String,
    pub instructions: String,
    pub required_names: Json<Vec<String>>,
    pub device: String,
    pub minutes: i32,
    pub dataset_id: Option<String>,
    pub marks: i32,
    pub ai_help: String,
    pub solution_key: Option<String>,
    pub checks_key: Option<String>,
    pub measured_seconds: Option<i32>,
    pub measured_memory_mb: Option<i32>,
    pub measured_at: Option<OffsetDateTime>,
    pub has_draft: bool,
}

const COLUMNS: &str = "e.id, e.position, e.title, e.aim, e.instructions, \
     e.required_names, e.device::text AS device, e.minutes, e.dataset_id, e.marks, \
     e.ai_help::text AS ai_help, e.solution_key, e.checks_key, e.measured_seconds, \
     e.measured_memory_mb, e.measured_at, \
     EXISTS (SELECT 1 FROM labs_experiment_drafts d WHERE d.experiment_id = e.id) AS has_draft";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Measured {
    pub seconds: u32,
    pub memory_mb: Option<u32>,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Planning {
    pub memory_with_margin_mb: u32,
    pub slots_per_student: Option<u32>,
    pub seats: u32,
    pub memory_too_high: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExperimentBody {
    pub id: Uuid,
    pub position: u32,
    pub title: String,
    pub aim: String,
    pub instructions: String,
    pub required_names: Vec<String>,
    pub device: Device,
    pub minutes: u32,
    pub dataset_id: Option<String>,
    pub marks: u32,
    pub ai_help: AiHelp,
    pub has_solution: bool,
    pub has_checks: bool,
    pub has_draft: bool,
    pub measured: Option<Measured>,
    pub planning: Option<Planning>,
}

#[derive(Clone, Debug, Serialize)]
pub struct StudentExperiment {
    pub position: u32,
    pub title: String,
    pub aim: String,
    pub instructions: String,
    pub required_names: Vec<String>,
    pub device: Device,
    pub minutes: u32,
    pub dataset_id: Option<String>,
    pub marks: u32,
    pub ai_help: AiHelp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Removed,
    Changed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentChange {
    pub title: String,
    pub change: ChangeKind,
    pub fields: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChangeNotice {
    pub version: u32,
    pub from_version: u32,
    pub note: String,
    pub changes: Vec<ExperimentChange>,
    pub moved_assignments: u32,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

#[derive(Clone, Debug, Serialize)]
pub struct Readiness {
    pub trial_passed: bool,
    pub seats: Option<u32>,
    pub warnings: Vec<String>,
}

fn device_of(text: &str) -> Result<Device, LabError> {
    match text {
        "cpu" => Ok(Device::Cpu),
        "gpu" => Ok(Device::Gpu),
        _ => Err(LabError::StoredValue("device")),
    }
}

fn ai_help_of(text: &str) -> Result<AiHelp, LabError> {
    match text {
        "full" => Ok(AiHelp::Full),
        "hints" => Ok(AiHelp::Hints),
        "off" => Ok(AiHelp::Off),
        _ => Err(LabError::StoredValue("ai_help")),
    }
}

fn device_text(device: Device) -> &'static str {
    match device {
        Device::Cpu => "cpu",
        Device::Gpu => "gpu",
    }
}

fn ai_help_text(help: AiHelp) -> &'static str {
    match help {
        AiHelp::Full => "full",
        AiHelp::Hints => "hints",
        AiHelp::Off => "off",
    }
}

fn invalid(field: &'static str, reason: &str) -> LabError {
    LabError::Invalid(Invalid::new(field, reason))
}

impl ExperimentFields {
    pub fn validated(mut self) -> Result<Self, LabError> {
        self.title = self.title.trim().to_owned();
        if self.title.is_empty() || self.title.chars().count() > 200 {
            return Err(invalid(
                "title",
                "Give the experiment a title of at most 200 characters.",
            ));
        }
        if self.aim.len() > MAX_TEXT || self.instructions.len() > MAX_TEXT {
            return Err(invalid(
                "instructions",
                "The aim and instructions must each be under 20,000 characters.",
            ));
        }
        if !(1..=600).contains(&self.minutes) {
            return Err(invalid("minutes", "Minutes must be between 1 and 600."));
        }
        if self.marks > 1000 {
            return Err(invalid("marks", "Marks must be at most 1000."));
        }
        self.required_names = self
            .required_names
            .iter()
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .collect();
        let python_name = |name: &String| {
            let mut chars = name.chars();
            chars
                .next()
                .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        };
        if self.required_names.len() > MAX_NAMES || !self.required_names.iter().all(python_name) {
            return Err(invalid(
                "required_names",
                "Required names must be Python names such as train_model or accuracy, at most 20.",
            ));
        }
        self.dataset_id = self
            .dataset_id
            .map(|id| id.trim().to_owned())
            .filter(|id| !id.is_empty());
        Ok(self)
    }
}

pub(crate) fn planning(memory_mb: u32, settings: &PlannerSettings) -> Planning {
    let slots = planner::slots_per_student(memory_mb, settings);
    let with_margin =
        u64::from(memory_mb) * u64::from(settings.memory_margin_percent.saturating_add(100)) / 100;
    Planning {
        memory_with_margin_mb: u32::try_from(with_margin).unwrap_or(u32::MAX),
        slots_per_student: slots,
        seats: slots.map_or(0, |slots| planner::seats(settings.lab_shares(), slots)),
        memory_too_high: slots.is_none(),
    }
}

impl ExperimentRow {
    fn measured(&self) -> Result<Option<Measured>, LabError> {
        match (self.measured_seconds, self.measured_at) {
            (Some(seconds), Some(at)) => Ok(Some(Measured {
                seconds: store::read_number(seconds, "measured_seconds")?,
                memory_mb: self
                    .measured_memory_mb
                    .map(|memory| store::read_number(memory, "measured_memory_mb"))
                    .transpose()?,
                at,
            })),
            _ => Ok(None),
        }
    }

    pub(crate) fn body(&self, settings: &PlannerSettings) -> Result<ExperimentBody, LabError> {
        let device = device_of(&self.device)?;
        let measured = self.measured()?;
        let planning = match (device, measured.and_then(|measured| measured.memory_mb)) {
            (Device::Gpu, Some(memory)) => Some(planning(memory, settings)),
            _ => None,
        };
        Ok(ExperimentBody {
            id: self.id,
            position: store::read_number(self.position, "position")?,
            title: self.title.clone(),
            aim: self.aim.clone(),
            instructions: self.instructions.clone(),
            required_names: self.required_names.0.clone(),
            device,
            minutes: store::read_number(self.minutes, "minutes")?,
            dataset_id: self.dataset_id.clone(),
            marks: store::read_number(self.marks, "marks")?,
            ai_help: ai_help_of(&self.ai_help)?,
            has_solution: self.solution_key.is_some(),
            has_checks: self.checks_key.is_some(),
            has_draft: self.has_draft,
            measured,
            planning,
        })
    }

    pub(crate) fn for_students(&self) -> Result<StudentExperiment, LabError> {
        Ok(StudentExperiment {
            position: store::read_number(self.position, "position")?,
            title: self.title.clone(),
            aim: self.aim.clone(),
            instructions: self.instructions.clone(),
            required_names: self.required_names.0.clone(),
            device: device_of(&self.device)?,
            minutes: store::read_number(self.minutes, "minutes")?,
            dataset_id: self.dataset_id.clone(),
            marks: store::read_number(self.marks, "marks")?,
            ai_help: ai_help_of(&self.ai_help)?,
        })
    }

    fn compared(&self) -> Value {
        serde_json::json!({
            "aim": self.aim,
            "instructions": self.instructions,
            "required_names": self.required_names.0,
            "device": self.device,
            "minutes": self.minutes,
            "dataset": self.dataset_id,
            "marks": self.marks,
            "ai_help": self.ai_help,
        })
    }
}

pub(crate) async fn load_settings(
    executor: impl PgExecutor<'_>,
) -> Result<PlannerSettings, LabError> {
    let value: Option<Value> =
        sqlx::query_scalar("SELECT value FROM studio_settings WHERE name = $1")
            .bind(SETTINGS_NAME)
            .fetch_optional(executor)
            .await?;
    Ok(value
        .and_then(|value| serde_json::from_value::<PlannerSettings>(value).ok())
        .filter(PlannerSettings::is_valid)
        .unwrap_or_default())
}

pub(crate) async fn of_version(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    version: i32,
) -> Result<Vec<ExperimentRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM labs_experiments e WHERE e.lab_id = $1 AND e.lab_version = $2 \
         ORDER BY e.position"
    ))
    .bind(lab.as_uuid())
    .bind(version)
    .fetch_all(executor)
    .await
}

async fn find(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    version: i32,
    id: Uuid,
) -> Result<ExperimentRow, LabError> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM labs_experiments e \
         WHERE e.lab_id = $1 AND e.lab_version = $2 AND e.id = $3"
    ))
    .bind(lab.as_uuid())
    .bind(version)
    .bind(id)
    .fetch_optional(executor)
    .await?
    .ok_or(LabError::ExperimentNotFound)
}

pub(crate) fn blob_key(lab: LabId, experiment: Uuid, name: &str) -> Result<BlobKey, LabError> {
    Ok(BlobKey::new(format!(
        "lab-experiments/{lab}/{experiment}/{name}"
    ))?)
}

pub(crate) fn draft_key(
    lab: LabId,
    experiment: Uuid,
    draft: Uuid,
    name: &str,
) -> Result<BlobKey, LabError> {
    Ok(BlobKey::new(format!(
        "lab-experiments/{lab}/{experiment}/drafts/{draft}/{name}"
    ))?)
}

pub(crate) struct Editing {
    pub lab: LabId,
    pub version: i32,
}

pub(crate) async fn editable(
    connection: &mut PgConnection,
    caller: &Caller,
    (lab, number): (LabId, VersionNumber),
) -> Result<Editing, LabError> {
    let lab = reached_lab(connection, caller, lab, Need::Edit).await?;
    store::lock_version(connection, lab.id, number)
        .await?
        .ok_or(LabError::VersionNotFound(number.get()))?
        .ensure_draft(&lab.slug)?;
    Ok(Editing {
        lab: lab.id,
        version: stored_number(number.get(), "version")?,
    })
}

pub(crate) async fn visible(
    connection: &mut PgConnection,
    caller: &Caller,
    (lab, number): (LabId, VersionNumber),
) -> Result<(LabId, i32), LabError> {
    let lab = reached_lab(connection, caller, lab, Need::See).await?;
    let version = stored_number(number.get(), "version")?;
    let exists: Option<i32> =
        sqlx::query_scalar("SELECT number FROM labs_versions WHERE lab_id = $1 AND number = $2")
            .bind(lab.id.as_uuid())
            .bind(version)
            .fetch_optional(&mut *connection)
            .await?;
    exists.ok_or(LabError::VersionNotFound(number.get()))?;
    Ok((lab.id, version))
}

pub async fn list(
    state: &PluginState,
    caller: &Caller,
    path: (LabId, VersionNumber),
) -> Result<(Vec<ExperimentBody>, Readiness), LabError> {
    let mut connection = state.db.pool().acquire().await?;
    let (lab, version) = visible(&mut connection, caller, path).await?;
    let settings = load_settings(&mut *connection).await?;
    let rows = of_version(&mut *connection, lab, version).await?;
    let bodies = rows
        .iter()
        .map(|row| row.body(&settings))
        .collect::<Result<Vec<_>, _>>()?;
    let trial_passed = trial_passed(&mut *connection, lab, version).await?;
    Ok((bodies.clone(), readiness(&bodies, trial_passed)))
}

pub(crate) fn readiness(experiments: &[ExperimentBody], trial_passed: bool) -> Readiness {
    let mut warnings = Vec::new();
    let mut seats: Option<u32> = None;
    for experiment in experiments {
        if !experiment.has_solution || !experiment.has_checks {
            warnings.push(format!(
                "{} has no solution or no checks yet, so the trial run cannot check it.",
                experiment.title
            ));
        }
        if experiment.device != Device::Gpu {
            continue;
        }
        match &experiment.planning {
            None => warnings.push(format!(
                "{} has not been measured on a GPU yet. Run a trial before booking.",
                experiment.title
            )),
            Some(planning) if planning.memory_too_high => warnings.push(format!(
                "{} needs about {} MB of GPU memory with the safety margin, more than one GPU share. Reduce the model or batch size before booking.",
                experiment.title, planning.memory_with_margin_mb
            )),
            Some(planning) => {
                seats = Some(seats.map_or(planning.seats, |seats| seats.min(planning.seats)));
            }
        }
    }
    Readiness {
        trial_passed,
        seats,
        warnings,
    }
}

pub(crate) async fn trial_passed(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    version: i32,
) -> Result<bool, sqlx::Error> {
    let passed: Option<bool> = sqlx::query_scalar(
        "SELECT t.outcome = 'checked' AND NOT EXISTS ( \
             SELECT 1 FROM jsonb_array_elements(t.checks) c WHERE NOT (c->>'passed')::boolean) \
         FROM labs_trials t \
         WHERE t.lab_id = $1 AND t.lab_version = $2 AND t.outcome IS NOT NULL \
           AND t.started_at >= COALESCE(( \
               SELECT max(e.updated_at) FROM labs_experiments e \
               WHERE e.lab_id = $1 AND e.lab_version = $2), '-infinity') \
         ORDER BY t.started_at DESC LIMIT 1",
    )
    .bind(lab.as_uuid())
    .bind(version)
    .fetch_optional(executor)
    .await?;
    Ok(passed.unwrap_or(false))
}

pub(crate) async fn count(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    version: i32,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM labs_experiments WHERE lab_id = $1 AND lab_version = $2",
    )
    .bind(lab.as_uuid())
    .bind(version)
    .fetch_one(executor)
    .await
}

pub async fn add(
    state: &PluginState,
    caller: &Caller,
    path: (LabId, VersionNumber),
    fields: ExperimentFields,
) -> Result<ExperimentBody, LabError> {
    let fields = fields.validated()?;
    let mut tx = state.db.pool().begin().await?;
    let editing = editable(&mut tx, caller, path).await?;
    let position: i32 = sqlx::query_scalar(
        "SELECT COALESCE(max(position) + 1, 0) FROM labs_experiments \
         WHERE lab_id = $1 AND lab_version = $2",
    )
    .bind(editing.lab.as_uuid())
    .bind(editing.version)
    .fetch_one(&mut *tx)
    .await?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO labs_experiments (id, lab_id, lab_version, position, title, aim, instructions, \
         required_names, device, minutes, dataset_id, marks, ai_help, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9::labs_device, $10, $11, $12, \
         $13::labs_ai_help, $14, $14)",
    )
    .bind(id)
    .bind(editing.lab.as_uuid())
    .bind(editing.version)
    .bind(position)
    .bind(&fields.title)
    .bind(&fields.aim)
    .bind(&fields.instructions)
    .bind(Json(&fields.required_names))
    .bind(device_text(fields.device))
    .bind(stored_number(fields.minutes, "minutes")?)
    .bind(&fields.dataset_id)
    .bind(stored_number(fields.marks, "marks")?)
    .bind(ai_help_text(fields.ai_help))
    .bind(state.clock.now())
    .execute(&mut *tx)
    .await?;
    let settings = load_settings(&mut *tx).await?;
    let row = find(&mut *tx, editing.lab, editing.version, id).await?;
    tx.commit().await?;
    row.body(&settings)
}

pub async fn edit(
    state: &PluginState,
    caller: &Caller,
    path: (LabId, VersionNumber),
    id: Uuid,
    fields: ExperimentFields,
) -> Result<ExperimentBody, LabError> {
    let fields = fields.validated()?;
    let mut tx = state.db.pool().begin().await?;
    let editing = editable(&mut tx, caller, path).await?;
    find(&mut *tx, editing.lab, editing.version, id).await?;
    sqlx::query(
        "UPDATE labs_experiments SET title = $2, aim = $3, instructions = $4, required_names = $5, \
         device = $6::labs_device, minutes = $7, dataset_id = $8, marks = $9, \
         ai_help = $10::labs_ai_help, updated_at = $11 WHERE id = $1",
    )
    .bind(id)
    .bind(&fields.title)
    .bind(&fields.aim)
    .bind(&fields.instructions)
    .bind(Json(&fields.required_names))
    .bind(device_text(fields.device))
    .bind(stored_number(fields.minutes, "minutes")?)
    .bind(&fields.dataset_id)
    .bind(stored_number(fields.marks, "marks")?)
    .bind(ai_help_text(fields.ai_help))
    .bind(state.clock.now())
    .execute(&mut *tx)
    .await?;
    let settings = load_settings(&mut *tx).await?;
    let row = find(&mut *tx, editing.lab, editing.version, id).await?;
    tx.commit().await?;
    row.body(&settings)
}

pub async fn remove(
    state: &PluginState,
    caller: &Caller,
    path: (LabId, VersionNumber),
    id: Uuid,
) -> Result<(), LabError> {
    let mut tx = state.db.pool().begin().await?;
    let editing = editable(&mut tx, caller, path).await?;
    let removed = find(&mut *tx, editing.lab, editing.version, id).await?;
    sqlx::query("DELETE FROM labs_experiments WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE labs_experiments SET position = position - 1, updated_at = $4 \
         WHERE lab_id = $1 AND lab_version = $2 AND position > $3",
    )
    .bind(editing.lab.as_uuid())
    .bind(editing.version)
    .bind(removed.position)
    .bind(state.clock.now())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Private {
    Solution,
    Checks,
}

impl Private {
    pub fn file(self) -> &'static str {
        match self {
            Self::Solution => SOLUTION_FILE,
            Self::Checks => CHECKS_FILE,
        }
    }

    fn column(self) -> &'static str {
        match self {
            Self::Solution => "solution_key",
            Self::Checks => "checks_key",
        }
    }
}

pub fn notebook_of(code: &str) -> Vec<u8> {
    let notebook = serde_json::json!({
        "nbformat": 4,
        "nbformat_minor": 5,
        "metadata": {},
        "cells": [{
            "cell_type": "code",
            "metadata": {},
            "execution_count": null,
            "outputs": [],
            "source": code,
        }],
    });
    serde_json::to_vec(&notebook).unwrap_or_default()
}

pub(crate) fn solution_notebook(bytes: Vec<u8>) -> Result<Vec<u8>, LabError> {
    if serde_json::from_slice::<Value>(&bytes)
        .ok()
        .is_some_and(|value| value.get("cells").is_some_and(Value::is_array))
    {
        return Ok(bytes);
    }
    let code = String::from_utf8(bytes).map_err(|_| {
        invalid(
            "solution",
            "Upload the solution as a Jupyter notebook or as Python source.",
        )
    })?;
    Ok(notebook_of(&code))
}

async fn set_key(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    kind: Private,
    key: &BlobKey,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(&format!(
        "UPDATE labs_experiments SET {} = $2, updated_at = $3 WHERE id = $1",
        kind.column()
    ))
    .bind(id)
    .bind(key.as_str())
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn store_private(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    path: (LabId, VersionNumber),
    id: Uuid,
    (kind, bytes): (Private, Vec<u8>),
) -> Result<(), LabError> {
    let bytes = match kind {
        Private::Solution => solution_notebook(bytes)?,
        Private::Checks => bytes,
    };
    let mut tx = state.db.pool().begin().await?;
    let editing = editable(&mut tx, caller, path).await?;
    find(&mut *tx, editing.lab, editing.version, id).await?;
    let key = blob_key(editing.lab, id, kind.file())?;
    blobs.delete(&key).await?;
    blobs.put(&key, bytes).await?;
    set_key(&mut *tx, id, kind, &key, state.clock.now()).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn read_private(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    path: (LabId, VersionNumber),
    id: Uuid,
    kind: Private,
) -> Result<Vec<u8>, LabError> {
    let mut connection = state.db.pool().acquire().await?;
    let lab = reached_lab(&mut connection, caller, path.0, Need::Edit).await?;
    let version = stored_number(path.1.get(), "version")?;
    let row = find(&mut *connection, lab.id, version, id).await?;
    let key = match kind {
        Private::Solution => row.solution_key,
        Private::Checks => row.checks_key,
    }
    .ok_or_else(|| LabError::FileNotFound(kind.file().to_owned()))?;
    Ok(blobs.get(&BlobKey::new(key)?).await?)
}

pub(crate) async fn copy_rows(
    connection: &mut PgConnection,
    blobs: &dyn BlobStore,
    from: (LabId, i32),
    to: (LabId, i32),
    now: OffsetDateTime,
) -> Result<(), LabError> {
    for row in of_version(&mut *connection, from.0, from.1).await? {
        let id = Uuid::now_v7();
        let mut keys = Vec::new();
        for (key, kind) in [
            (&row.solution_key, Private::Solution),
            (&row.checks_key, Private::Checks),
        ] {
            keys.push(match key {
                Some(key) => {
                    let target = blob_key(to.0, id, kind.file())?;
                    match blobs.get(&BlobKey::new(key.clone())?).await {
                        Ok(bytes) => {
                            blobs.delete(&target).await?;
                            blobs.put(&target, bytes).await?;
                            Some(target.to_string())
                        }
                        Err(BlobError::NotFound(_)) => None,
                        Err(error) => return Err(error.into()),
                    }
                }
                None => None,
            });
        }
        sqlx::query(
            "INSERT INTO labs_experiments (id, lab_id, lab_version, position, title, aim, \
             instructions, required_names, device, minutes, dataset_id, marks, ai_help, \
             solution_key, checks_key, measured_seconds, measured_memory_mb, measured_at, \
             created_at, updated_at) \
             SELECT $1, $2, $3, position, title, aim, instructions, required_names, device, \
             minutes, dataset_id, marks, ai_help, $4, $5, measured_seconds, measured_memory_mb, \
             measured_at, $6, $6 FROM labs_experiments WHERE id = $7",
        )
        .bind(id)
        .bind(to.0.as_uuid())
        .bind(to.1)
        .bind(&keys[0])
        .bind(&keys[1])
        .bind(now)
        .bind(row.id)
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

pub(crate) fn changes(before: &[ExperimentRow], after: &[ExperimentRow]) -> Vec<ExperimentChange> {
    let mut changes = Vec::new();
    for new in after {
        match before.iter().find(|old| old.title == new.title) {
            None => changes.push(ExperimentChange {
                title: new.title.clone(),
                change: ChangeKind::Added,
                fields: Vec::new(),
            }),
            Some(old) => {
                let (old_fields, new_fields) = (old.compared(), new.compared());
                let mut fields: Vec<String> = new_fields
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter(|(name, value)| old_fields.get(name.as_str()) != Some(value))
                    .map(|(name, _)| name.clone())
                    .collect();
                if old.solution_key.is_some() != new.solution_key.is_some()
                    || old.checks_key.is_some() != new.checks_key.is_some()
                {
                    fields.push("checks".to_owned());
                }
                if !fields.is_empty() {
                    fields.sort();
                    changes.push(ExperimentChange {
                        title: new.title.clone(),
                        change: ChangeKind::Changed,
                        fields,
                    });
                }
            }
        }
    }
    for old in before {
        if !after.iter().any(|new| new.title == old.title) {
            changes.push(ExperimentChange {
                title: old.title.clone(),
                change: ChangeKind::Removed,
                fields: Vec::new(),
            });
        }
    }
    changes
}

#[derive(FromRow)]
struct ChangeRow {
    version: i32,
    from_version: i32,
    note: String,
    changes: Json<Vec<ExperimentChange>>,
    moved_assignments: i32,
    created_at: OffsetDateTime,
}

pub(crate) async fn change_notice(
    executor: impl PgExecutor<'_>,
    lab: LabId,
    version: i32,
) -> Result<Option<ChangeNotice>, LabError> {
    let row: Option<ChangeRow> = sqlx::query_as(
        "SELECT version, from_version, note, changes, moved_assignments, created_at \
         FROM labs_version_changes WHERE lab_id = $1 AND version = $2",
    )
    .bind(lab.as_uuid())
    .bind(version)
    .fetch_optional(executor)
    .await?;
    row.map(|row| {
        Ok(ChangeNotice {
            version: store::read_number(row.version, "version")?,
            from_version: store::read_number(row.from_version, "from_version")?,
            note: row.note,
            changes: row.changes.0,
            moved_assignments: store::read_number(row.moved_assignments, "moved_assignments")?,
            at: row.created_at,
        })
    })
    .transpose()
}

pub(crate) async fn record_measurement(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    seconds: u32,
    memory_mb: Option<u32>,
    at: OffsetDateTime,
) -> Result<(), LabError> {
    sqlx::query(
        "UPDATE labs_experiments SET measured_seconds = $2, measured_memory_mb = $3, \
         measured_at = $4 WHERE id = $1",
    )
    .bind(id)
    .bind(stored_number(seconds, "measured_seconds")?)
    .bind(
        memory_mb
            .map(|memory| stored_number(memory, "measured_memory_mb"))
            .transpose()?,
    )
    .bind(at)
    .execute(executor)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(title: &str, minutes: i32, solution: bool) -> ExperimentRow {
        ExperimentRow {
            id: Uuid::nil(),
            position: 0,
            title: title.to_owned(),
            aim: String::new(),
            instructions: String::new(),
            required_names: Json(Vec::new()),
            device: "gpu".to_owned(),
            minutes,
            dataset_id: None,
            marks: 5,
            ai_help: "full".to_owned(),
            solution_key: solution.then(|| "key".to_owned()),
            checks_key: Some("checks".to_owned()),
            measured_seconds: None,
            measured_memory_mb: None,
            measured_at: None,
            has_draft: false,
        }
    }

    #[test]
    fn the_change_summary_lists_added_removed_and_changed_experiments() {
        let before = [row("Load data", 20, true), row("Train", 30, true)];
        let after = [row("Load data", 25, true), row("Evaluate", 10, false)];

        let changes = changes(&before, &after);

        assert_eq!(
            changes,
            vec![
                ExperimentChange {
                    title: "Load data".to_owned(),
                    change: ChangeKind::Changed,
                    fields: vec!["minutes".to_owned()],
                },
                ExperimentChange {
                    title: "Evaluate".to_owned(),
                    change: ChangeKind::Added,
                    fields: Vec::new(),
                },
                ExperimentChange {
                    title: "Train".to_owned(),
                    change: ChangeKind::Removed,
                    fields: Vec::new(),
                },
            ]
        );
    }

    #[test]
    fn measured_memory_maps_to_the_planner_seats() {
        let settings = PlannerSettings::default();

        let small = planning(4_000, &settings);
        let half = planning(9_000, &settings);
        let whole = planning(18_000, &settings);
        let huge = planning(30_000, &settings);

        assert_eq!((small.slots_per_student, small.seats), (Some(1), 32));
        assert_eq!((half.slots_per_student, half.seats), (Some(2), 16));
        assert_eq!((whole.slots_per_student, whole.seats), (Some(4), 8));
        assert!(huge.memory_too_high);
        assert_eq!(huge.seats, 0);
    }

    #[test]
    fn plain_python_solutions_become_a_one_cell_notebook() -> Result<(), LabError> {
        let notebook = solution_notebook(b"answer = 42".to_vec())?;
        let value: Value = serde_json::from_slice(&notebook).unwrap_or_default();

        assert_eq!(value["cells"][0]["source"], "answer = 42");
        assert!(solution_notebook(vec![0xff, 0xfe]).is_err());
        Ok(())
    }
}

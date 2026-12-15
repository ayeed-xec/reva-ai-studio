pub(crate) mod store;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgConnection;
use studio_plugin::{Caller, PluginState};
use studio_ports::blobs::{BlobError, BlobKey, BlobStore};
use studio_ports::planning::{SeatPlan, SeatPlanner};
use time::OffsetDateTime;
use uuid::Uuid;

pub(crate) use self::store::ExperimentRow;
use self::store::NewFields;
use crate::access::Need;
use crate::domain::{Invalid, LabId, VersionNumber};
use crate::error::LabError;
use crate::service::reached_lab;
use crate::store::{self as lab_store, stored_number};

pub const SOLUTION_FILE: &str = "solution.ipynb";
pub const CHECKS_FILE: &str = "checks.py";
const MAX_NAMES: usize = 20;
const MAX_TEXT: usize = 20_000;

pub(crate) type Seats = Option<std::sync::Arc<dyn SeatPlanner>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Device {
    Cpu,
    Gpu,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiHelp {
    #[default]
    Full,
    Hints,
    Off,
}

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

impl From<SeatPlan> for Planning {
    fn from(plan: SeatPlan) -> Self {
        Self {
            memory_with_margin_mb: plan.memory_with_margin_mb,
            slots_per_student: plan.slots_per_student,
            seats: plan.seats,
            memory_too_high: plan.memory_too_high(),
        }
    }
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

fn python_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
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
        if self.required_names.len() > MAX_NAMES
            || !self.required_names.iter().all(|name| python_name(name))
        {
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

    fn stored(&self) -> Result<NewFields<'_>, LabError> {
        Ok(NewFields {
            title: &self.title,
            aim: &self.aim,
            instructions: &self.instructions,
            required_names: &self.required_names,
            device: device_text(self.device),
            minutes: stored_number(self.minutes, "minutes")?,
            dataset_id: self.dataset_id.as_deref(),
            marks: stored_number(self.marks, "marks")?,
            ai_help: ai_help_text(self.ai_help),
        })
    }
}

impl ExperimentRow {
    fn measured(&self) -> Result<Option<Measured>, LabError> {
        match (self.measured_seconds, self.measured_at) {
            (Some(seconds), Some(at)) => Ok(Some(Measured {
                seconds: lab_store::read_number(seconds, "measured_seconds")?,
                memory_mb: self
                    .measured_memory_mb
                    .map(|memory| lab_store::read_number(memory, "measured_memory_mb"))
                    .transpose()?,
                at,
            })),
            _ => Ok(None),
        }
    }

    async fn body(&self, seats: Option<&dyn SeatPlanner>) -> Result<ExperimentBody, LabError> {
        let device = device_of(&self.device)?;
        let measured = self.measured()?;
        let planning = match (
            device,
            measured.and_then(|measured| measured.memory_mb),
            seats,
        ) {
            (Device::Gpu, Some(memory), Some(seats)) => Some(Planning::from(
                seats
                    .plan(memory)
                    .await
                    .map_err(|error| LabError::Planning(error.to_string()))?,
            )),
            _ => None,
        };
        Ok(ExperimentBody {
            id: self.id,
            position: lab_store::read_number(self.position, "position")?,
            title: self.title.clone(),
            aim: self.aim.clone(),
            instructions: self.instructions.clone(),
            required_names: self.required_names.0.clone(),
            device,
            minutes: lab_store::read_number(self.minutes, "minutes")?,
            dataset_id: self.dataset_id.clone(),
            marks: lab_store::read_number(self.marks, "marks")?,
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
            position: lab_store::read_number(self.position, "position")?,
            title: self.title.clone(),
            aim: self.aim.clone(),
            instructions: self.instructions.clone(),
            required_names: self.required_names.0.clone(),
            device: device_of(&self.device)?,
            minutes: lab_store::read_number(self.minutes, "minutes")?,
            dataset_id: self.dataset_id.clone(),
            marks: lab_store::read_number(self.marks, "marks")?,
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

pub(crate) async fn of_version(
    executor: impl sqlx::PgExecutor<'_>,
    lab: LabId,
    version: i32,
) -> Result<Vec<ExperimentRow>, LabError> {
    Ok(store::of_version(executor, lab, version).await?)
}

pub(crate) async fn find(
    executor: impl sqlx::PgExecutor<'_>,
    lab: LabId,
    version: i32,
    id: Uuid,
) -> Result<ExperimentRow, LabError> {
    store::find(executor, lab, version, id)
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
    lab_store::lock_version(connection, lab.id, number)
        .await?
        .ok_or(LabError::VersionNotFound(number.get()))?
        .ensure_draft(&lab.slug)?;
    Ok(Editing {
        lab: lab.id,
        version: stored_number(number.get(), "version")?,
    })
}

async fn visible(
    connection: &mut PgConnection,
    caller: &Caller,
    (lab, number): (LabId, VersionNumber),
) -> Result<(LabId, i32), LabError> {
    let lab = reached_lab(connection, caller, lab, Need::See).await?;
    let version = stored_number(number.get(), "version")?;
    if !store::version_exists(&mut *connection, lab.id, version).await? {
        return Err(LabError::VersionNotFound(number.get()));
    }
    Ok((lab.id, version))
}

pub async fn list(
    state: &PluginState,
    seats: Option<&dyn SeatPlanner>,
    caller: &Caller,
    path: (LabId, VersionNumber),
) -> Result<(Vec<ExperimentBody>, Readiness), LabError> {
    let mut connection = state.db.pool().acquire().await?;
    let (lab, version) = visible(&mut connection, caller, path).await?;
    let rows = store::of_version(&mut *connection, lab, version).await?;
    let mut bodies = Vec::new();
    for row in &rows {
        bodies.push(row.body(seats).await?);
    }
    let trial_passed = store::trial_passed(&mut *connection, lab, version).await?;
    let readiness = readiness(&bodies, trial_passed);
    Ok((bodies, readiness))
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
        match (&experiment.planning, &experiment.measured) {
            (None, None) => warnings.push(format!(
                "{} has not been measured on a GPU yet. Run a trial before booking.",
                experiment.title
            )),
            (None, Some(_)) => warnings.push(format!(
                "The trial of {} could not report its GPU memory, so the seats are not known yet.",
                experiment.title
            )),
            (Some(planning), _) if planning.memory_too_high => warnings.push(format!(
                "{} needs about {} MB of GPU memory with the safety margin, more than one GPU share. Reduce the model or batch size before booking.",
                experiment.title, planning.memory_with_margin_mb
            )),
            (Some(planning), _) => {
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
    executor: impl sqlx::PgExecutor<'_>,
    lab: LabId,
    version: i32,
) -> Result<bool, LabError> {
    Ok(store::trial_passed(executor, lab, version).await?)
}

pub(crate) async fn count(
    executor: impl sqlx::PgExecutor<'_>,
    lab: LabId,
    version: i32,
) -> Result<i64, LabError> {
    Ok(store::count(executor, lab, version).await?)
}

pub async fn add(
    state: &PluginState,
    seats: Option<&dyn SeatPlanner>,
    caller: &Caller,
    path: (LabId, VersionNumber),
    fields: ExperimentFields,
) -> Result<ExperimentBody, LabError> {
    let fields = fields.validated()?;
    let mut tx = state.db.pool().begin().await?;
    let editing = editable(&mut tx, caller, path).await?;
    let id = Uuid::now_v7();
    store::insert(
        &mut *tx,
        (editing.lab, editing.version, id),
        &fields.stored()?,
        state.clock.now(),
    )
    .await?;
    let row = find(&mut *tx, editing.lab, editing.version, id).await?;
    tx.commit().await?;
    row.body(seats).await
}

pub async fn edit(
    state: &PluginState,
    seats: Option<&dyn SeatPlanner>,
    caller: &Caller,
    path: (LabId, VersionNumber),
    (id, fields): (Uuid, ExperimentFields),
) -> Result<ExperimentBody, LabError> {
    let fields = fields.validated()?;
    let mut tx = state.db.pool().begin().await?;
    let editing = editable(&mut tx, caller, path).await?;
    find(&mut *tx, editing.lab, editing.version, id).await?;
    store::update(&mut *tx, id, &fields.stored()?, state.clock.now()).await?;
    let row = find(&mut *tx, editing.lab, editing.version, id).await?;
    tx.commit().await?;
    row.body(seats).await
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
    store::delete(&mut *tx, id).await?;
    store::close_gap(
        &mut *tx,
        (editing.lab, editing.version),
        removed.position,
        state.clock.now(),
    )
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
}

pub(crate) async fn set_key(
    executor: impl sqlx::PgExecutor<'_>,
    id: Uuid,
    kind: Private,
    key: &BlobKey,
    now: OffsetDateTime,
) -> Result<(), LabError> {
    match kind {
        Private::Solution => store::set_solution_key(executor, id, key.as_str(), now).await?,
        Private::Checks => store::set_checks_key(executor, id, key.as_str(), now).await?,
    }
    Ok(())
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
        .is_ok_and(|value| value.get("cells").is_some_and(Value::is_array))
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

async fn copied_blob(
    blobs: &dyn BlobStore,
    key: Option<&String>,
    target: BlobKey,
) -> Result<Option<String>, LabError> {
    let Some(key) = key else {
        return Ok(None);
    };
    match blobs.get(&BlobKey::new(key.clone())?).await {
        Ok(bytes) => {
            blobs.delete(&target).await?;
            blobs.put(&target, bytes).await?;
            Ok(Some(target.to_string()))
        }
        Err(BlobError::NotFound(_)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(crate) async fn copy_rows(
    connection: &mut PgConnection,
    blobs: &dyn BlobStore,
    from: (LabId, i32),
    to: (LabId, i32),
    (now, with_private): (OffsetDateTime, bool),
) -> Result<(), LabError> {
    for mut row in store::of_version(&mut *connection, from.0, from.1).await? {
        if !with_private {
            row.solution_key = None;
            row.checks_key = None;
        }
        let id = Uuid::now_v7();
        let solution = copied_blob(
            blobs,
            row.solution_key.as_ref(),
            blob_key(to.0, id, SOLUTION_FILE)?,
        )
        .await?;
        let checks = copied_blob(
            blobs,
            row.checks_key.as_ref(),
            blob_key(to.0, id, CHECKS_FILE)?,
        )
        .await?;
        store::insert_copy(
            &mut *connection,
            row.id,
            (to.0, to.1, id),
            (solution.as_deref(), checks.as_deref()),
            now,
        )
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

pub(crate) async fn change_notice(
    executor: impl sqlx::PgExecutor<'_>,
    lab: LabId,
    version: i32,
) -> Result<Option<ChangeNotice>, LabError> {
    store::change(executor, lab, version)
        .await?
        .map(|row| {
            Ok(ChangeNotice {
                version: lab_store::read_number(row.version, "version")?,
                from_version: lab_store::read_number(row.from_version, "from_version")?,
                note: row.note,
                changes: row.changes.0,
                moved_assignments: lab_store::read_number(
                    row.moved_assignments,
                    "moved_assignments",
                )?,
                at: row.created_at,
            })
        })
        .transpose()
}

pub(crate) async fn record_measurement(
    executor: impl sqlx::PgExecutor<'_>,
    id: Uuid,
    seconds: u32,
    memory_mb: Option<u32>,
    at: OffsetDateTime,
) -> Result<(), LabError> {
    store::record_measurement(
        executor,
        id,
        stored_number(seconds, "measured_seconds")?,
        memory_mb
            .map(|memory| stored_number(memory, "measured_memory_mb"))
            .transpose()?,
        at,
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use sqlx::types::Json;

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
    fn a_gpu_experiment_too_big_for_a_share_warns_and_the_smallest_seat_count_wins() {
        let gpu = |title: &str, planning: Option<Planning>| ExperimentBody {
            id: Uuid::nil(),
            position: 0,
            title: title.to_owned(),
            aim: String::new(),
            instructions: String::new(),
            required_names: Vec::new(),
            device: Device::Gpu,
            minutes: 30,
            dataset_id: None,
            marks: 0,
            ai_help: AiHelp::Full,
            has_solution: true,
            has_checks: true,
            has_draft: false,
            measured: None,
            planning,
        };
        let plan = |slots: Option<u32>, seats: u32| Planning {
            memory_with_margin_mb: 1,
            slots_per_student: slots,
            seats,
            memory_too_high: slots.is_none(),
        };

        let ready = readiness(
            &[
                gpu("Small", Some(plan(Some(1), 32))),
                gpu("Half", Some(plan(Some(2), 16))),
                gpu("Huge", Some(plan(None, 0))),
            ],
            true,
        );

        assert_eq!(ready.seats, Some(16));
        assert_eq!(ready.warnings.len(), 1);
        assert!(ready.warnings[0].starts_with("Huge needs about"));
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

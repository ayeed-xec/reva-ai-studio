use std::fmt;
use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use studio_plugin::Permission;
use studio_ports::grading::{CheckResult, GradingOutcome, TimeLimit};
use time::OffsetDateTime;
use uuid::Uuid;

pub const DEFAULT_TIME_LIMIT_SECONDS: u32 = 120;
const LONGEST_TITLE: usize = 200;
const LONGEST_REASON: usize = 2_000;
const SUPPORTED_FORMAT: u64 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(transparent)]
#[sqlx(transparent)]
pub struct AssignmentId(Uuid);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(transparent)]
#[sqlx(transparent)]
pub struct LabId(Uuid);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(transparent)]
#[sqlx(transparent)]
pub struct SubmissionId(Uuid);

impl AssignmentId {
    pub const fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }

    pub const fn as_uuid(self) -> Uuid {
        self.0
    }
}

impl LabId {
    pub const fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }

    pub const fn as_uuid(self) -> Uuid {
        self.0
    }
}

impl SubmissionId {
    pub fn generate() -> Self {
        Self(Uuid::now_v7())
    }
}

impl fmt::Display for AssignmentId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl fmt::Display for SubmissionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "grading_state", rename_all = "snake_case")]
pub enum SubmissionState {
    Queued,
    Graded,
    TimedOut,
    Stopped,
}

impl SubmissionState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "waiting to be graded",
            Self::Graded => "graded",
            Self::TimedOut => "exceeded the time limit",
            Self::Stopped => "stopped before the checks ran",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Duty {
    Review,
    Release,
    Extend,
}

impl Duty {
    pub fn permission(self) -> Permission {
        match self {
            Self::Review => crate::REVIEW,
            Self::Release => crate::RELEASE,
            Self::Extend => crate::EXTEND,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Invalid(String);

impl Invalid {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Title(String);

impl Title {
    pub fn new(text: &str) -> Result<Self, Invalid> {
        let text = text.trim();
        if text.is_empty() {
            return Err(Invalid::new("Give the assignment a title."));
        }
        if text.chars().count() > LONGEST_TITLE {
            return Err(Invalid::new(format!(
                "Shorten the title to at most {LONGEST_TITLE} characters."
            )));
        }
        Ok(Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reason(String);

impl Reason {
    pub fn for_score(text: &str) -> Result<Self, Invalid> {
        Self::new(
            text,
            "Say why the score is being changed; the reason is kept with the audit record and shown to the student.",
        )
    }

    pub fn for_extension(text: &str) -> Result<Self, Invalid> {
        Self::new(
            text,
            "Say why this student gets more time; the reason is kept with the extension and shown to the student.",
        )
    }

    fn new(text: &str, missing: &str) -> Result<Self, Invalid> {
        let text = text.trim();
        if text.is_empty() {
            return Err(Invalid::new(missing));
        }
        if text.chars().count() > LONGEST_REASON {
            return Err(Invalid::new(format!(
                "Shorten the reason to at most {LONGEST_REASON} characters."
            )));
        }
        Ok(Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

pub struct Setup {
    pub lab: LabId,
    pub title: Title,
    pub checks: String,
    pub time_limit: TimeLimit,
    pub points_possible: NonZeroU32,
}

impl Setup {
    pub fn new(
        lab: LabId,
        title: &str,
        checks: String,
        time_limit_seconds: u32,
        points_possible: u32,
    ) -> Result<Self, Invalid> {
        if checks.trim().is_empty() {
            return Err(Invalid::new(
                "checks.py is empty. Add at least one check_ function.",
            ));
        }
        Ok(Self {
            lab,
            title: Title::new(title)?,
            checks,
            time_limit: TimeLimit::from_seconds(time_limit_seconds).map_err(|_| {
                Invalid::new(format!(
                    "Set a time limit between {} and {} seconds.",
                    TimeLimit::SHORTEST,
                    TimeLimit::LONGEST
                ))
            })?,
            points_possible: NonZeroU32::new(points_possible)
                .ok_or_else(|| Invalid::new("An assignment must be worth at least one point."))?,
        })
    }
}

pub fn cleared_notebook(submitted: &[u8]) -> Result<Vec<u8>, Invalid> {
    let unreadable =
        || Invalid::new("The file is not a Jupyter notebook. Upload the .ipynb file of your lab.");
    let notebook: Value = serde_json::from_slice(submitted).map_err(|_| unreadable())?;
    let format = notebook
        .get("nbformat")
        .and_then(Value::as_u64)
        .ok_or_else(unreadable)?;
    if format != SUPPORTED_FORMAT {
        return Err(Invalid::new(
            "The notebook is in an old format. Open it in JupyterLab, save it, then upload it again.",
        ));
    }
    let cells = notebook
        .get("cells")
        .and_then(Value::as_array)
        .ok_or_else(unreadable)?
        .iter()
        .map(|cell| cleared_cell(cell).ok_or_else(unreadable))
        .collect::<Result<Vec<_>, _>>()?;
    let mut cleared = Map::new();
    cleared.insert("cells".to_owned(), Value::Array(cells));
    cleared.insert("metadata".to_owned(), Value::Object(Map::new()));
    cleared.insert("nbformat".to_owned(), Value::from(SUPPORTED_FORMAT));
    cleared.insert(
        "nbformat_minor".to_owned(),
        notebook
            .get("nbformat_minor")
            .cloned()
            .unwrap_or_else(|| Value::from(0)),
    );
    serde_json::to_vec(&cleared).map_err(|_| unreadable())
}

fn cleared_cell(cell: &Value) -> Option<Value> {
    let kind = cell.get("cell_type")?.as_str()?;
    let mut cleared = Map::new();
    cleared.insert("cell_type".to_owned(), Value::from(kind));
    if let Some(id) = cell.get("id") {
        cleared.insert("id".to_owned(), id.clone());
    }
    cleared.insert("metadata".to_owned(), Value::Object(Map::new()));
    cleared.insert(
        "source".to_owned(),
        Value::from(source_text(cell.get("source")?)?),
    );
    match kind {
        "code" => {
            cleared.insert("outputs".to_owned(), Value::Array(Vec::new()));
            cleared.insert("execution_count".to_owned(), Value::Null);
        }
        "markdown" | "raw" => {
            if let Some(attachments) = cell.get("attachments") {
                cleared.insert("attachments".to_owned(), attachments.clone());
            }
        }
        _ => return None,
    }
    Some(Value::Object(cleared))
}

fn source_text(source: &Value) -> Option<String> {
    match source {
        Value::String(text) => Some(text.clone()),
        Value::Array(lines) => lines.iter().map(Value::as_str).collect(),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grade {
    pub state: SubmissionState,
    pub earned: u32,
    pub possible: NonZeroU32,
    pub detail: Option<String>,
    pub checks: Vec<CheckResult>,
}

pub fn not_graded(possible: NonZeroU32) -> Grade {
    Grade {
        state: SubmissionState::Stopped,
        earned: 0,
        possible,
        detail: Some(
            "The studio could not run the checks on this submission after many tries. Your work is kept. Submit again, or ask your instructor to mark it."
                .to_owned(),
        ),
        checks: Vec::new(),
    }
}

fn storable(text: &str) -> String {
    text.replace('\0', "")
}

pub fn grade(outcome: &GradingOutcome, possible: NonZeroU32, limit: TimeLimit) -> Grade {
    let unscored = |state, detail: String, checks| Grade {
        state,
        earned: 0,
        possible,
        detail: Some(detail),
        checks,
    };
    match outcome {
        GradingOutcome::Checked { checks, .. } => {
            let checks: Vec<CheckResult> = checks
                .iter()
                .map(|check| CheckResult {
                    name: storable(&check.name),
                    message: storable(&check.message),
                    ..check.clone()
                })
                .collect();
            let total = checks
                .iter()
                .try_fold(0_u32, |sum, check| sum.checked_add(check.points));
            if total != Some(possible.get()) {
                return unscored(
                    SubmissionState::Stopped,
                    format!(
                        "checks.py awards {} points in total, but the assignment is worth {possible}. Your instructor needs to correct the checks; your work is kept.",
                        total.map_or_else(|| "too many".to_owned(), |total| total.to_string())
                    ),
                    checks,
                );
            }
            Grade {
                state: SubmissionState::Graded,
                earned: checks
                    .iter()
                    .filter(|check| check.passed)
                    .map(|check| check.points)
                    .sum(),
                possible,
                detail: None,
                checks,
            }
        }
        GradingOutcome::TimedOut { .. } => unscored(
            SubmissionState::TimedOut,
            format!(
                "The notebook was still running when the {}-second time limit passed. Make the slow cells faster, then submit again.",
                limit.seconds()
            ),
            Vec::new(),
        ),
        GradingOutcome::Stopped { reason, .. } => {
            unscored(SubmissionState::Stopped, storable(reason), Vec::new())
        }
    }
}

pub fn extended_due(
    asked: OffsetDateTime,
    batch_due: OffsetDateTime,
) -> Result<OffsetDateTime, Invalid> {
    if asked <= batch_due {
        return Err(Invalid::new(
            "An extension must end after the batch's due date. Pick a later date and time.",
        ));
    }
    Ok(asked)
}

pub fn adjusted_points(points: u32, possible: NonZeroU32) -> Result<u32, Invalid> {
    if points > possible.get() {
        return Err(Invalid::new(format!(
            "The assignment is worth {possible} points; give between 0 and {possible}."
        )));
    }
    Ok(points)
}

#[cfg(test)]
mod tests;

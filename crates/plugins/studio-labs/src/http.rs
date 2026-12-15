use std::sync::Arc;

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use studio_plugin::Problem;
use studio_ports::blobs::BlobStore;
use studio_ports::live_class::LiveClassError;
use time::OffsetDateTime;

use crate::capacity::{ClassSlot, Refused};
use crate::domain::{
    ClassSlotId, CohortId, FileName, LabId, Manifest, Rejected, Rung, RuntimeKind, VersionNumber,
};
use crate::error::LabError;
use crate::store;

pub(crate) type Files = Arc<dyn BlobStore>;

#[derive(Serialize, Deserialize)]
pub(crate) struct ManifestFields {
    rung: Rung,
    runtime: RuntimeKind,
    memory_mb: Option<u32>,
    input_tokens: u32,
    output_tokens: u32,
}

impl ManifestFields {
    pub(crate) fn of(manifest: &Manifest) -> Self {
        Self {
            rung: manifest.rung,
            runtime: manifest.runtime.kind(),
            memory_mb: manifest.runtime.memory_mb(),
            input_tokens: manifest.input_tokens.get(),
            output_tokens: manifest.output_tokens.get(),
        }
    }

    pub(crate) fn manifest(&self) -> Result<Manifest, LabError> {
        Ok(Manifest::new(
            self.rung,
            self.runtime,
            self.memory_mb,
            self.input_tokens,
            self.output_tokens,
        )?)
    }
}

#[derive(Serialize)]
pub(crate) struct ClassSlotBody {
    id: ClassSlotId,
    cohort_id: CohortId,
    name: String,
    #[serde(with = "time::serde::rfc3339")]
    starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    ends_at: OffsetDateTime,
}

impl ClassSlotBody {
    pub(crate) fn of(slot: &ClassSlot) -> Self {
        Self {
            id: slot.id,
            cohort_id: slot.cohort,
            name: slot.name.to_string(),
            starts_at: slot.period.starts_at(),
            ends_at: slot.period.ends_at(),
        }
    }

    pub(crate) fn joined(
        id: Option<ClassSlotId>,
        cohort_id: CohortId,
        name: Option<String>,
        period: (Option<OffsetDateTime>, Option<OffsetDateTime>),
    ) -> Option<Self> {
        Some(Self {
            id: id?,
            cohort_id,
            name: name?,
            starts_at: period.0?,
            ends_at: period.1?,
        })
    }
}

pub(crate) fn version_path(
    (lab, version): (LabId, u32),
) -> Result<(LabId, VersionNumber), Problem> {
    let number = VersionNumber::new(version).ok_or(LabError::VersionNotFound(version))?;
    Ok((lab, number))
}

pub(crate) fn file_name(name: &str) -> Result<FileName, Problem> {
    Ok(FileName::parse(name).map_err(LabError::from)?)
}

pub(crate) fn version_of(number: i32) -> Result<u32, Problem> {
    Ok(store::read_number(number, "version")?)
}

pub(crate) fn download(name: &FileName, bytes: Vec<u8>) -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        bytes,
    )
        .into_response()
}

fn status_of(error: &LabError) -> (StatusCode, &'static str) {
    match error {
        LabError::Invalid(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_field"),
        LabError::Rejected(Rejected::Published { .. }) => {
            (StatusCode::CONFLICT, "version_published")
        }
        LabError::Rejected(Rejected::DraftExists { .. }) => (StatusCode::CONFLICT, "draft_exists"),
        LabError::Rejected(Rejected::BundleIncomplete { .. }) => {
            (StatusCode::UNPROCESSABLE_ENTITY, "bundle_incomplete")
        }
        LabError::Refused(Refused::ClassSlotRequired) => {
            (StatusCode::UNPROCESSABLE_ENTITY, "class_slot_required")
        }
        LabError::Refused(Refused::OtherCohort(_)) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "class_slot_of_other_cohort",
        ),
        LabError::Refused(Refused::Conflict(_)) => (StatusCode::CONFLICT, "capacity_conflict"),
        LabError::LabNotFound => (StatusCode::NOT_FOUND, "lab_not_found"),
        LabError::VersionNotFound(_) => (StatusCode::NOT_FOUND, "version_not_found"),
        LabError::SlugTaken(_) => (StatusCode::CONFLICT, "slug_taken"),
        LabError::ClassSlotNotFound => (StatusCode::NOT_FOUND, "class_slot_not_found"),
        LabError::AlreadyAssigned => (StatusCode::CONFLICT, "already_assigned"),
        LabError::AssignmentNotFound => (StatusCode::NOT_FOUND, "assignment_not_found"),
        LabError::NotLead => (StatusCode::FORBIDDEN, "not_lab_lead"),
        LabError::TeamLocked => (StatusCode::FORBIDDEN, "team_locked"),
        LabError::NotLabTeacher => (StatusCode::FORBIDDEN, "not_lab_teacher"),
        LabError::NotBatchTeacher => (StatusCode::FORBIDDEN, "not_batch_teacher"),
        LabError::LastLead => (StatusCode::CONFLICT, "last_lead"),
        LabError::NotFaculty(_) => (StatusCode::UNPROCESSABLE_ENTITY, "not_faculty"),
        LabError::PersonNotFound => (StatusCode::NOT_FOUND, "person_not_found"),
        LabError::Role(_) => (StatusCode::INTERNAL_SERVER_ERROR, "role_refused"),
        LabError::LiveClass(LiveClassError::Refused(_)) => {
            (StatusCode::UNPROCESSABLE_ENTITY, "answer_length_refused")
        }
        LabError::LiveClass(LiveClassError::Unavailable(_)) => {
            (StatusCode::SERVICE_UNAVAILABLE, "class_figures_unavailable")
        }
        LabError::Roster(_) => (StatusCode::SERVICE_UNAVAILABLE, "class_lists_unavailable"),
        LabError::Submissions(_) => (StatusCode::SERVICE_UNAVAILABLE, "submissions_unavailable"),
        LabError::ExperimentNotFound => (StatusCode::NOT_FOUND, "experiment_not_found"),
        LabError::TrialRequired => (StatusCode::CONFLICT, "trial_required"),
        LabError::NoDraft => (StatusCode::NOT_FOUND, "no_draft"),
        LabError::DraftingOff => (StatusCode::UNPROCESSABLE_ENTITY, "drafting_off"),
        LabError::DraftFailed(_) => (StatusCode::BAD_GATEWAY, "draft_failed"),
        LabError::NothingToCorrect => (StatusCode::CONFLICT, "nothing_to_correct"),
        LabError::FileNotFound(_) => (StatusCode::NOT_FOUND, "file_not_found"),
        LabError::Files(_) | LabError::FileKey(_) => {
            (StatusCode::SERVICE_UNAVAILABLE, "lab_files_unavailable")
        }
        LabError::Database(_)
        | LabError::StoredValue(_)
        | LabError::Users(_)
        | LabError::Planning(_) => (StatusCode::SERVICE_UNAVAILABLE, "labs_unavailable"),
    }
}

impl From<LabError> for Problem {
    fn from(error: LabError) -> Self {
        if let LabError::Role(refused) = error {
            return refused.into();
        }
        let (status, code) = status_of(&error);
        if status != StatusCode::SERVICE_UNAVAILABLE {
            return Problem::new(status, code, error.to_string());
        }
        tracing::error!(%error, "a labs request failed");
        let message = if code == "lab_files_unavailable" {
            "Lab files could not be read or stored. Try again in a minute; if it keeps failing, ask an administrator to check the lab file store."
        } else if code == "class_figures_unavailable" {
            "The live class figures could not be read right now. They refresh on their own; if this stays, ask an administrator to check the studio."
        } else if code == "class_lists_unavailable" {
            "Your batches could not be read right now. Try again in a minute."
        } else if code == "submissions_unavailable" {
            "Who has submitted could not be read right now. Try again in a minute."
        } else {
            "Labs could not be read from the database. Try again in a minute; if it keeps failing, check the server log."
        };
        Problem::new(status, code, message)
    }
}

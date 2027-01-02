use axum::http::StatusCode;
use studio_auth::error::AuthError;
use studio_auth::roles::RoleError;
use studio_plugin::Problem;
use uuid::Uuid;

use crate::cohort::{CohortId, InvalidCohort};
use crate::requests::InvalidRequest;
use crate::roster::RosterRefused;
use crate::staff::InvalidDetails;

#[derive(Debug, thiserror::Error)]
pub(crate) enum PeopleError {
    #[error("no batch has the id {0}")]
    CohortNotFound(CohortId),
    #[error("the caller does not teach {0}")]
    NotTeaching(String),
    #[error("the caller may only read the class list of {0}")]
    ReadOnlyRoster(String),
    #[error("no student with roll number {0} is on the class list")]
    NotOnClassList(String),
    #[error("a batch named {0} already exists")]
    CohortNameTaken(String),
    #[error(transparent)]
    InvalidCohort(#[from] InvalidCohort),
    #[error(transparent)]
    Roster(#[from] RosterRefused),
    #[error("{0} roster rows have errors")]
    RosterHasErrors(usize),
    #[error("no user has the id {0}")]
    PersonNotFound(Uuid),
    #[error("the caller tried to disable their own account")]
    DisablingYourself,
    #[error("{0} is not a faculty member")]
    NotFaculty(String),
    #[error("{0} is not a faculty member, so has no staff details")]
    NoStaffDetails(String),
    #[error(transparent)]
    InvalidDetails(#[from] InvalidDetails),
    #[error("no request has this id")]
    RequestNotFound,
    #[error("the student already has an open request")]
    RequestAlreadyOpen,
    #[error("the request was already {0}")]
    RequestAlreadyDecided(String),
    #[error("an administrator tried to decide their own request")]
    OwnRequest,
    #[error("{0} is not in a batch the caller teaches")]
    NotYourStudent(String),
    #[error(transparent)]
    InvalidRequest(#[from] InvalidRequest),
    #[error("the database could not complete the request: {0}")]
    Database(#[from] sqlx::Error),
    #[error("the audit log could not be written: {0}")]
    Audit(#[from] studio_db::DbError),
    #[error("the user list could not be read: {0}")]
    Users(#[from] AuthError),
    #[error(transparent)]
    Role(#[from] RoleError),
}

fn not_on_class_list(roll_number: &str) -> Problem {
    Problem::new(
        StatusCode::NOT_FOUND,
        "student_not_on_class_list",
        format!(
            "No student with roll number {roll_number} is on this class list. They may already have been removed; refresh the page."
        ),
    )
}

impl From<PeopleError> for Problem {
    fn from(error: PeopleError) -> Self {
        match error {
            PeopleError::CohortNotFound(_) => Self::new(
                StatusCode::NOT_FOUND,
                "cohort_not_found",
                "This batch does not exist. It may have been removed; go back to the list of batches.",
            ),
            PeopleError::NotTeaching(name) => Self::new(
                StatusCode::FORBIDDEN,
                "not_assigned",
                format!("You do not teach {name}. Ask the AI Lab administrators to add you."),
            ),
            PeopleError::NotOnClassList(roll_number) => not_on_class_list(&roll_number),
            PeopleError::ReadOnlyRoster(name) => Self::new(
                StatusCode::FORBIDDEN,
                "roster_read_only",
                format!(
                    "You can see the class list of {name} but not change it. Ask a teacher of {name} or the AI Lab administrators to import it."
                ),
            ),
            PeopleError::Role(error) => error.into(),
            PeopleError::CohortNameTaken(name) => Self::new(
                StatusCode::CONFLICT,
                "cohort_name_taken",
                format!("A batch named {name} already exists. Choose another name."),
            ),
            PeopleError::InvalidCohort(invalid) => Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_cohort",
                invalid.to_string(),
            ),
            PeopleError::Roster(refused) => Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "roster_refused",
                refused.to_string(),
            ),
            PeopleError::RosterHasErrors(count) => Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "roster_has_errors",
                format!(
                    "Nothing was imported because {count} rows have errors. Preview the file to see them, fix the rows and import again."
                ),
            ),
            PeopleError::PersonNotFound(_) => Self::new(
                StatusCode::NOT_FOUND,
                "person_not_found",
                "No one with this id has signed in. Faculty appear once they have signed in at least once.",
            ),
            PeopleError::DisablingYourself => Self::new(
                StatusCode::CONFLICT,
                "disabling_yourself",
                "You cannot disable your own account. Ask another administrator to do it.",
            ),
            PeopleError::NotFaculty(name) => Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "not_faculty",
                format!("{name} is not a faculty member, so cannot be assigned to a batch."),
            ),
            PeopleError::NoStaffDetails(_) | PeopleError::InvalidDetails(_) => {
                crate::staff::problem(&error)
            }
            PeopleError::RequestNotFound => Self::new(
                StatusCode::NOT_FOUND,
                "request_not_found",
                "This request does not exist any more. Go back to the list and refresh it.",
            ),
            PeopleError::RequestAlreadyOpen => Self::new(
                StatusCode::CONFLICT,
                "request_already_open",
                "You already have a request waiting for an answer. Wait for the decision before sending another.",
            ),
            PeopleError::RequestAlreadyDecided(status) => Self::new(
                StatusCode::CONFLICT,
                "request_already_decided",
                format!("This request was already {status}. Refresh the list to see the latest."),
            ),
            PeopleError::OwnRequest => Self::new(
                StatusCode::FORBIDDEN,
                "own_request",
                "You cannot approve or decline your own request for GPU hours. Ask another administrator to decide it.",
            ),
            PeopleError::NotYourStudent(name) => Self::new(
                StatusCode::FORBIDDEN,
                "not_your_student",
                format!("{name} is not in a class you teach, so you cannot endorse this request."),
            ),
            PeopleError::InvalidRequest(invalid) => Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_request",
                invalid.to_string(),
            ),
            PeopleError::Database(_) | PeopleError::Users(_) | PeopleError::Audit(_) => {
                tracing::error!(%error, "a people request failed");
                Self::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "people_unavailable",
                    "The people records could not be read or saved. Try again in a minute; if it keeps failing, check the server log.",
                )
            }
        }
    }
}

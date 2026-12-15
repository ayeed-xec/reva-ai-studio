use studio_auth::error::AuthError;
use studio_auth::roles::RoleError;
use studio_ports::blobs::BlobError;
use studio_ports::live_class::LiveClassError;
use studio_ports::roster::RosterError;
use studio_ports::submissions::SubmissionsError;
use studio_ports::value::InvalidValue;

use crate::capacity::Refused;
use crate::domain::{Invalid, Rejected};

#[derive(Debug, thiserror::Error)]
pub enum LabError {
    #[error(transparent)]
    Invalid(#[from] Invalid),
    #[error(transparent)]
    Rejected(#[from] Rejected),
    #[error(transparent)]
    Refused(#[from] Refused),
    #[error("No lab with that id is among your labs. Open it from your lab list.")]
    LabNotFound,
    #[error("This lab has no version {0}. Open the lab again to see its versions.")]
    VersionNotFound(u32),
    #[error("Another lab already uses the slug {0}. Choose a different slug.")]
    SlugTaken(String),
    #[error(
        "That class session no longer exists. Choose a class session from the list, or plan a new one."
    )]
    ClassSlotNotFound,
    #[error(
        "This version is already published to that batch. Pick another batch, or start a new version to change it."
    )]
    AlreadyAssigned,
    #[error(
        "Only this lab's lead can change its files and settings. Ask the lead to make the change, or to make you a lead."
    )]
    NotLead,
    #[error(
        "Only this lab's lead or the AI Lab administrators can change who teaches it. Ask the lead."
    )]
    TeamLocked,
    #[error("You do not teach this lab. Ask its lead or the AI Lab administrators to add you.")]
    NotLabTeacher,
    #[error("You do not teach this batch. Ask the AI Lab administrators to add you.")]
    NotBatchTeacher,
    #[error("Choose a new lead first. This lab is published, so it must keep at least one lead.")]
    LastLead,
    #[error(
        "{0} is not faculty, so they cannot teach a lab. Ask the AI Lab administrators to give them the Faculty role first."
    )]
    NotFaculty(String),
    #[error(
        "No one with that id has signed in to the studio. They need to sign in once before they can join a lab."
    )]
    PersonNotFound,
    #[error("This lab is not open to you, or it does not exist. Open it from your lab list.")]
    AssignmentNotFound,
    #[error(
        "This version has no experiment with that id. Open the lab again to see its experiments."
    )]
    ExperimentNotFound,
    #[error(
        "Run a trial of this version and let every check pass before publishing, or confirm that you publish it untested."
    )]
    TrialRequired,
    #[error("This experiment has no AI draft waiting for review. Ask the AI to draft one first.")]
    NoDraft,
    #[error(
        "AI drafting is not turned on for this studio. Upload the solution and checks yourself, or ask the AI Lab administrators to configure a model."
    )]
    DraftingOff,
    #[error(
        "The AI could not draft a solution and checks: {0}. Try again, or write them yourself."
    )]
    DraftFailed(String),
    #[error(
        "A correction needs an earlier published version of this lab. Publish the first version to a batch instead."
    )]
    NothingToCorrect,
    #[error("the GPU planner could not be used: {0}")]
    Planning(String),
    #[error("The lab bundle has no file named {0}.")]
    FileNotFound(String),
    #[error("lab files could not be used: {0}")]
    Files(#[from] BlobError),
    #[error("a lab file key could not be formed: {0}")]
    FileKey(#[from] InvalidValue),
    #[error(transparent)]
    Role(#[from] RoleError),
    #[error("the user list could not be read: {0}")]
    Users(#[from] AuthError),
    #[error("the class lists could not be read: {0}")]
    Roster(#[from] RosterError),
    #[error("the submissions could not be read: {0}")]
    Submissions(#[from] SubmissionsError),
    #[error(transparent)]
    LiveClass(#[from] LiveClassError),
    #[error("the labs database could not be used: {0}")]
    Database(#[from] sqlx::Error),
    #[error("column {0} holds a value the labs plugin does not accept")]
    StoredValue(&'static str),
}

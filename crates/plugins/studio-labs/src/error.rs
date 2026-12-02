use studio_ports::blobs::BlobError;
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
    #[error("No class slot with that id exists. Choose a class slot from the list, or add one.")]
    ClassSlotNotFound,
    #[error("This version is already assigned to that cohort. Choose another cohort.")]
    AlreadyAssigned,
    #[error("This lab is not open to you, or it does not exist. Open it from your lab list.")]
    AssignmentNotFound,
    #[error("The lab bundle has no file named {0}.")]
    FileNotFound(String),
    #[error("lab files could not be used: {0}")]
    Files(#[from] BlobError),
    #[error("a lab file key could not be formed: {0}")]
    FileKey(#[from] InvalidValue),
    #[error("the labs database could not be used: {0}")]
    Database(#[from] sqlx::Error),
    #[error("column {0} holds a value the labs plugin does not accept")]
    StoredValue(&'static str),
}

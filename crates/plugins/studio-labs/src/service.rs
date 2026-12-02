use sqlx::PgConnection;
use studio_plugin::events::LabPublished;
use studio_plugin::{PluginState, UserId};
use studio_ports::blobs::BlobStore;

use crate::bundle;
use crate::capacity::{self, AssignmentWindow, CapacityCheck, ClassSlot};
use crate::domain::{
    AssignmentId, ClassSlotId, CohortId, FileName, Lab, LabId, Manifest, Version, VersionNumber,
    ensure_bundle_complete,
};
use crate::error::LabError;
use crate::store::{self, AssignmentRow, LabListing, NewAssignment, OpenLabRow};

const SLUG_CONSTRAINT: &str = "labs_labs_slug_key";
const ASSIGNMENT_CONSTRAINT: &str = "labs_assignments_lab_id_version_cohort_id_key";

pub struct VersionFiles {
    pub version: Version,
    pub files: Vec<FileName>,
}

pub struct LabDetail {
    pub lab: Lab,
    pub versions: Vec<VersionFiles>,
    pub assignments: Vec<AssignmentRow>,
}

pub struct Publication {
    pub cohort: CohortId,
    pub class_slot: Option<ClassSlotId>,
    pub window: AssignmentWindow,
}

pub struct OpenLab {
    pub row: OpenLabRow,
    pub files: Vec<FileName>,
}

fn violates(error: &LabError, constraint: &str) -> bool {
    match error {
        LabError::Database(error) => {
            error
                .as_database_error()
                .and_then(|error| error.constraint())
                == Some(constraint)
        }
        _ => false,
    }
}

async fn owned_lab(
    connection: &mut PgConnection,
    lab: LabId,
    owner: UserId,
) -> Result<Lab, LabError> {
    store::find_lab(connection, lab, owner)
        .await?
        .ok_or(LabError::LabNotFound)
}

async fn locked_version(
    connection: &mut PgConnection,
    lab: LabId,
    number: VersionNumber,
) -> Result<Version, LabError> {
    store::lock_version(connection, lab, number)
        .await?
        .ok_or(LabError::VersionNotFound(number.get()))
}

async fn class_slot(
    connection: &mut PgConnection,
    id: Option<ClassSlotId>,
) -> Result<Option<ClassSlot>, LabError> {
    match id {
        Some(id) => Ok(Some(
            store::find_class_slot(connection, id)
                .await?
                .ok_or(LabError::ClassSlotNotFound)?,
        )),
        None => Ok(None),
    }
}

pub async fn create_lab(
    state: &PluginState,
    owner: UserId,
    lab: &Lab,
    manifest: &Manifest,
) -> Result<(), LabError> {
    let mut tx = state.db.pool().begin().await?;
    store::insert_lab(&mut *tx, lab, owner)
        .await
        .map_err(LabError::from)
        .map_err(|error| {
            if violates(&error, SLUG_CONSTRAINT) {
                LabError::SlugTaken(lab.slug.to_string())
            } else {
                error
            }
        })?;
    store::insert_version(&mut *tx, lab.id, VersionNumber::FIRST, manifest).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn labs_of(state: &PluginState, owner: UserId) -> Result<Vec<LabListing>, LabError> {
    Ok(store::labs_owned_by(state.db.pool(), owner).await?)
}

pub async fn lab_detail(
    state: &PluginState,
    blobs: &dyn BlobStore,
    owner: UserId,
    lab: LabId,
) -> Result<LabDetail, LabError> {
    let pool = state.db.pool();
    let lab = store::find_lab(pool, lab, owner)
        .await?
        .ok_or(LabError::LabNotFound)?;
    let mut versions = Vec::new();
    for version in store::versions(pool, lab.id).await? {
        let files = bundle::files(blobs, lab.id, version.number).await?;
        versions.push(VersionFiles { version, files });
    }
    let assignments = store::assignments_of_lab(pool, lab.id).await?;
    Ok(LabDetail {
        lab,
        versions,
        assignments,
    })
}

pub async fn edit_manifest(
    state: &PluginState,
    owner: UserId,
    lab: LabId,
    number: VersionNumber,
    manifest: &Manifest,
) -> Result<(), LabError> {
    let mut tx = state.db.pool().begin().await?;
    let lab = owned_lab(&mut tx, lab, owner).await?;
    locked_version(&mut tx, lab.id, number)
        .await?
        .ensure_draft(&lab.slug)?;
    store::update_manifest(&mut *tx, lab.id, number, manifest).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn store_file(
    state: &PluginState,
    blobs: &dyn BlobStore,
    owner: UserId,
    (lab, number): (LabId, VersionNumber),
    name: &FileName,
    bytes: Vec<u8>,
) -> Result<(), LabError> {
    let mut tx = state.db.pool().begin().await?;
    let lab = owned_lab(&mut tx, lab, owner).await?;
    locked_version(&mut tx, lab.id, number)
        .await?
        .ensure_draft(&lab.slug)?;
    bundle::replace(blobs, lab.id, number, name, bytes).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn remove_file(
    state: &PluginState,
    blobs: &dyn BlobStore,
    owner: UserId,
    (lab, number): (LabId, VersionNumber),
    name: &FileName,
) -> Result<(), LabError> {
    let mut tx = state.db.pool().begin().await?;
    let lab = owned_lab(&mut tx, lab, owner).await?;
    locked_version(&mut tx, lab.id, number)
        .await?
        .ensure_draft(&lab.slug)?;
    blobs
        .delete(&bundle::file_key(lab.id, number, name)?)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn read_own_file(
    state: &PluginState,
    blobs: &dyn BlobStore,
    owner: UserId,
    (lab, number): (LabId, VersionNumber),
    name: &FileName,
) -> Result<Vec<u8>, LabError> {
    let lab = store::find_lab(state.db.pool(), lab, owner)
        .await?
        .ok_or(LabError::LabNotFound)?;
    bundle::read(blobs, lab.id, number, name).await
}

pub async fn start_version(
    state: &PluginState,
    blobs: &dyn BlobStore,
    owner: UserId,
    lab: LabId,
) -> Result<VersionNumber, LabError> {
    let mut tx = state.db.pool().begin().await?;
    let lab = owned_lab(&mut tx, lab, owner).await?;
    let latest = store::lock_latest_version(&mut tx, lab.id)
        .await?
        .ok_or(LabError::StoredValue("version"))?;
    latest.ensure_published(&lab.slug)?;
    let next = latest
        .number
        .next()
        .ok_or(LabError::StoredValue("version"))?;
    store::insert_version(&mut *tx, lab.id, next, &latest.manifest).await?;
    bundle::copy(blobs, lab.id, latest.number, next).await?;
    tx.commit().await?;
    Ok(next)
}

pub async fn class_slots(state: &PluginState) -> Result<Vec<ClassSlot>, LabError> {
    store::class_slots_ending_after(state.db.pool(), state.clock.now()).await
}

pub async fn add_class_slot(
    state: &PluginState,
    created_by: UserId,
    slot: &ClassSlot,
) -> Result<(), LabError> {
    Ok(store::insert_class_slot(state.db.pool(), slot, created_by).await?)
}

pub async fn capacity(
    state: &PluginState,
    owner: UserId,
    (lab, number): (LabId, VersionNumber),
    slot: Option<ClassSlotId>,
) -> Result<CapacityCheck, LabError> {
    let mut connection = state.db.pool().acquire().await?;
    let lab = owned_lab(&mut connection, lab, owner).await?;
    let version = store::versions(&mut *connection, lab.id)
        .await?
        .into_iter()
        .find(|version| version.number == number)
        .ok_or(LabError::VersionNotFound(number.get()))?;
    let slot = class_slot(&mut connection, slot).await?;
    let reservations = match &slot {
        Some(slot) => store::reservations_overlapping(&mut *connection, slot.period).await?,
        None => Vec::new(),
    };
    Ok(capacity::check(
        version.manifest.rung,
        slot.as_ref(),
        &reservations,
    )?)
}

pub async fn publish(
    state: &PluginState,
    blobs: &dyn BlobStore,
    owner: UserId,
    (lab, number): (LabId, VersionNumber),
    publication: &Publication,
) -> Result<(AssignmentId, capacity::Capacity), LabError> {
    let mut tx = state.db.pool().begin().await?;
    store::serialize_publishing(&mut tx).await?;
    let lab = owned_lab(&mut tx, lab, owner).await?;
    let version = locked_version(&mut tx, lab.id, number).await?;
    ensure_bundle_complete(&bundle::files(blobs, lab.id, number).await?)?;
    let slot = class_slot(&mut tx, publication.class_slot).await?;
    let reservations = match &slot {
        Some(slot) => store::reservations_overlapping(&mut *tx, slot.period).await?,
        None => Vec::new(),
    };
    let capacity = capacity::plan_assignment(
        version.manifest.rung,
        publication.cohort,
        slot.as_ref(),
        &reservations,
    )?;
    let id = AssignmentId::generate();
    let assignment = NewAssignment {
        id,
        lab: lab.id,
        version: number,
        cohort: publication.cohort,
        class_slot: publication.class_slot,
        capacity,
        opens_at: publication.window.opens_at,
        due_at: publication.window.due_at,
        published_by: owner,
    };
    store::insert_assignment(&mut *tx, &assignment)
        .await
        .map_err(|error| {
            if violates(&error, ASSIGNMENT_CONSTRAINT) {
                LabError::AlreadyAssigned
            } else {
                error
            }
        })?;
    store::mark_published(&mut *tx, lab.id, number, state.clock.now()).await?;
    tx.commit().await?;
    state.publish(&LabPublished {
        lab_id: lab.id.as_uuid(),
        title: lab.title.to_string(),
    });
    Ok((id, capacity))
}

pub async fn open_labs(state: &PluginState) -> Result<Vec<OpenLabRow>, LabError> {
    Ok(store::open_assignments(state.db.pool(), state.clock.now(), None).await?)
}

async fn open_assignment(
    state: &PluginState,
    assignment: AssignmentId,
) -> Result<OpenLabRow, LabError> {
    store::open_assignments(state.db.pool(), state.clock.now(), Some(assignment))
        .await?
        .into_iter()
        .next()
        .ok_or(LabError::AssignmentNotFound)
}

pub async fn open_lab(
    state: &PluginState,
    blobs: &dyn BlobStore,
    assignment: AssignmentId,
) -> Result<OpenLab, LabError> {
    let row = open_assignment(state, assignment).await?;
    let version = store::read_version_number(row.version)?;
    let files = bundle::files(blobs, row.lab_id, version).await?;
    Ok(OpenLab { row, files })
}

pub async fn read_open_file(
    state: &PluginState,
    blobs: &dyn BlobStore,
    assignment: AssignmentId,
    name: &FileName,
) -> Result<Vec<u8>, LabError> {
    let row = open_assignment(state, assignment).await?;
    let version = store::read_version_number(row.version)?;
    bundle::read(blobs, row.lab_id, version, name).await
}

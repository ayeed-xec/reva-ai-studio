use std::num::NonZeroU32;

use sqlx::PgConnection;
use studio_db::jobs::{JobId, NewJob};
use studio_plugin::events::teaching::{LabPublished, SET_UP_GRADING_JOB, SetUpGrading};
use studio_plugin::{Caller, PluginState, Reach};
use studio_ports::blobs::BlobStore;
use studio_ports::roster::{BatchId, PersonId, Roster};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::AUTHOR;
use crate::access::{Need, reach, teaches_batch, visible_labs};
use crate::bundle;
use crate::capacity::{self, AssignmentWindow, CapacityCheck, ClassSlot};
use crate::domain::{
    AssignmentId, CHECKS, ClassSlotId, CohortId, FileName, Lab, LabId, Manifest, Version,
    VersionNumber, ensure_bundle_complete, for_students,
};
use crate::error::LabError;
use crate::store::{self, AssignmentRow, LabListing, LibrarySourceRow, NewAssignment, OpenLabRow};
use crate::team::{self, Acting, TeamRole};

const GRADING_ATTEMPTS: NonZeroU32 = NonZeroU32::MIN.saturating_add(19);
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
    pub library: Option<LibrarySourceRow>,
}

pub struct LibraryCopy {
    pub id: String,
    pub version: i32,
    pub files: Vec<(FileName, Vec<u8>)>,
}

pub struct Publication {
    pub acknowledged_untested: bool,
    pub cohort: CohortId,
    pub class_slot: Option<ClassSlotId>,
    pub window: AssignmentWindow,
}

pub struct OpenLab {
    pub row: OpenLabRow,
    pub files: Vec<FileName>,
}

pub(crate) struct Learner<'a> {
    pub caller: &'a Caller,
    pub roster: &'a dyn Roster,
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

pub(crate) async fn reached_lab(
    connection: &mut PgConnection,
    caller: &Caller,
    lab: LabId,
    need: Need,
) -> Result<Lab, LabError> {
    reach(caller, lab, need)?;
    store::find_lab(connection, lab)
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
    acting: &Acting<'_>,
    lab: &Lab,
    manifest: &Manifest,
    copy: Option<(&dyn BlobStore, &LibraryCopy)>,
) -> Result<(), LabError> {
    let mut tx = state.db.pool().begin().await?;
    store::insert_lab(&mut *tx, lab, acting.caller.user())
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
    if let Some((blobs, copy)) = copy {
        store::set_library_source(&mut *tx, lab.id, &copy.id, copy.version).await?;
        for (name, bytes) in &copy.files {
            bundle::replace(blobs, lab.id, VersionNumber::FIRST, name, bytes.clone()).await?;
        }
    }
    if acting.caller.reach(AUTHOR) != Some(&Reach::Everywhere) {
        let creator = acting.caller.user().as_uuid();
        team::appoint(state, acting, lab.id, creator, TeamRole::Lead, None).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn labs_of(state: &PluginState, caller: &Caller) -> Result<Vec<LabListing>, LabError> {
    Ok(store::labs_among(state.db.pool(), visible_labs(caller).as_deref()).await?)
}

pub async fn lab_detail(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    lab: LabId,
) -> Result<LabDetail, LabError> {
    let pool = state.db.pool();
    let mut connection = pool.acquire().await?;
    let lab = reached_lab(&mut connection, caller, lab, Need::See).await?;
    let mut versions = Vec::new();
    for version in store::versions(&mut *connection, lab.id).await? {
        let files = bundle::files(blobs, lab.id, version.number).await?;
        versions.push(VersionFiles { version, files });
    }
    let assignments = store::assignments_of_lab(&mut *connection, lab.id).await?;
    let library = store::library_source(&mut *connection, lab.id).await?;
    Ok(LabDetail {
        lab,
        versions,
        assignments,
        library,
    })
}

pub async fn edit_manifest(
    state: &PluginState,
    caller: &Caller,
    lab: LabId,
    number: VersionNumber,
    manifest: &Manifest,
) -> Result<(), LabError> {
    let mut tx = state.db.pool().begin().await?;
    let lab = reached_lab(&mut tx, caller, lab, Need::Edit).await?;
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
    caller: &Caller,
    (lab, number): (LabId, VersionNumber),
    name: &FileName,
    bytes: Vec<u8>,
) -> Result<(), LabError> {
    let mut tx = state.db.pool().begin().await?;
    let lab = reached_lab(&mut tx, caller, lab, Need::Edit).await?;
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
    caller: &Caller,
    (lab, number): (LabId, VersionNumber),
    name: &FileName,
) -> Result<(), LabError> {
    let mut tx = state.db.pool().begin().await?;
    let lab = reached_lab(&mut tx, caller, lab, Need::Edit).await?;
    locked_version(&mut tx, lab.id, number)
        .await?
        .ensure_draft(&lab.slug)?;
    blobs
        .delete(&bundle::file_key(lab.id, number, name)?)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn read_lab_file(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    (lab, number): (LabId, VersionNumber),
    name: &FileName,
) -> Result<Vec<u8>, LabError> {
    let mut connection = state.db.pool().acquire().await?;
    let lab = reached_lab(&mut connection, caller, lab, Need::See).await?;
    bundle::read(blobs, lab.id, number, name).await
}

pub async fn start_version(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    lab: LabId,
) -> Result<VersionNumber, LabError> {
    let mut tx = state.db.pool().begin().await?;
    let lab = reached_lab(&mut tx, caller, lab, Need::Edit).await?;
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
    crate::experiments::copy_rows(
        &mut tx,
        blobs,
        (
            lab.id,
            store::stored_number(latest.number.get(), "version")?,
        ),
        (lab.id, store::stored_number(next.get(), "version")?),
        (state.clock.now(), true),
    )
    .await?;
    tx.commit().await?;
    Ok(next)
}

pub async fn class_slots(state: &PluginState, caller: &Caller) -> Result<Vec<ClassSlot>, LabError> {
    Ok(
        store::class_slots_ending_after(state.db.pool(), state.clock.now())
            .await?
            .into_iter()
            .filter(|slot| teaches_batch(caller, slot.cohort).is_ok())
            .collect(),
    )
}

pub async fn add_class_slot(
    state: &PluginState,
    caller: &Caller,
    slot: &ClassSlot,
) -> Result<(), LabError> {
    teaches_batch(caller, slot.cohort)?;
    Ok(store::insert_class_slot(state.db.pool(), slot, caller.user()).await?)
}

pub async fn capacity(
    state: &PluginState,
    caller: &Caller,
    (lab, number): (LabId, VersionNumber),
    slot: Option<ClassSlotId>,
) -> Result<CapacityCheck, LabError> {
    let mut connection = state.db.pool().acquire().await?;
    let lab = reached_lab(&mut connection, caller, lab, Need::Publish).await?;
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
    caller: &Caller,
    (lab, number): (LabId, VersionNumber),
    publication: &Publication,
) -> Result<(AssignmentId, capacity::Capacity), LabError> {
    reach(caller, lab, Need::Publish)?;
    teaches_batch(caller, publication.cohort)?;
    let mut tx = state.db.pool().begin().await?;
    store::serialize_publishing(&mut tx).await?;
    let lab = reached_lab(&mut tx, caller, lab, Need::Publish).await?;
    let version = locked_version(&mut tx, lab.id, number).await?;
    ensure_bundle_complete(&bundle::files(blobs, lab.id, number).await?)?;
    if version.published_at.is_none() {
        crate::revisions::ensure_tried(
            &mut tx,
            caller,
            (lab.id, store::stored_number(number.get(), "version")?),
            publication.acknowledged_untested,
        )
        .await?;
    }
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
        published_by: caller.user(),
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
    let checks_key = bundle::file_key(lab.id, number, &FileName::parse(CHECKS)?)?;
    let published = LabPublished {
        assignment: id.as_uuid(),
        lab: lab.id.as_uuid(),
        batch: publication.cohort.as_uuid(),
        version: number.get(),
        title: lab.title.to_string(),
        checks_key: checks_key.to_string(),
        opens_at: publication.window.opens_at,
        due_at: publication.window.due_at,
        published_by: caller.user(),
    };
    queue_grading(
        &mut tx,
        &published.clone().into(),
        &id.as_uuid().to_string(),
        state.clock.now(),
    )
    .await?;
    tx.commit().await?;
    state.publish(&published);
    Ok((id, capacity))
}

pub(crate) async fn queue_grading(
    connection: &mut PgConnection,
    set_up: &SetUpGrading,
    key: &str,
    now: OffsetDateTime,
) -> Result<(), LabError> {
    let payload = serde_json::to_value(set_up).map_err(|_| LabError::StoredValue("job payload"))?;
    studio_db::store::enqueue_job(
        &mut *connection,
        &NewJob {
            id: JobId::generate(),
            kind: SET_UP_GRADING_JOB,
            idempotency_key: key,
            payload: &payload,
            max_attempts: GRADING_ATTEMPTS,
            run_at: now,
        },
    )
    .await
    .map_err(|_| LabError::StoredValue("job"))?;
    Ok(())
}

async fn batches_of(learner: &Learner<'_>) -> Result<Vec<Uuid>, LabError> {
    Ok(learner
        .roster
        .batches_of(PersonId::from_uuid(learner.caller.user().as_uuid()))
        .await?
        .into_iter()
        .map(BatchId::as_uuid)
        .collect())
}

pub async fn open_labs(
    state: &PluginState,
    learner: &Learner<'_>,
) -> Result<Vec<OpenLabRow>, LabError> {
    let batches = batches_of(learner).await?;
    Ok(store::open_assignments(state.db.pool(), state.clock.now(), &batches, None).await?)
}

async fn open_assignment(
    state: &PluginState,
    learner: &Learner<'_>,
    assignment: AssignmentId,
) -> Result<OpenLabRow, LabError> {
    let batches = batches_of(learner).await?;
    store::open_assignments(
        state.db.pool(),
        state.clock.now(),
        &batches,
        Some(assignment),
    )
    .await?
    .into_iter()
    .next()
    .ok_or(LabError::AssignmentNotFound)
}

pub async fn open_lab(
    state: &PluginState,
    blobs: &dyn BlobStore,
    learner: &Learner<'_>,
    assignment: AssignmentId,
) -> Result<OpenLab, LabError> {
    let row = open_assignment(state, learner, assignment).await?;
    let version = store::read_version_number(row.version)?;
    let files = bundle::files(blobs, row.lab_id, version)
        .await?
        .into_iter()
        .filter(for_students)
        .collect();
    Ok(OpenLab { row, files })
}

pub async fn read_open_file(
    state: &PluginState,
    blobs: &dyn BlobStore,
    learner: &Learner<'_>,
    assignment: AssignmentId,
    name: &FileName,
) -> Result<Vec<u8>, LabError> {
    if !for_students(name) {
        return Err(LabError::FileNotFound(name.to_string()));
    }
    let row = open_assignment(state, learner, assignment).await?;
    let version = store::read_version_number(row.version)?;
    bundle::read(blobs, row.lab_id, version, name).await
}

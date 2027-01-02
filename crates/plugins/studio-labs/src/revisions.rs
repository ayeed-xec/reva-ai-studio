use sqlx::PgConnection;
use studio_plugin::events::teaching::SetUpGrading;
use studio_plugin::{Caller, PluginState};
use studio_ports::blobs::BlobStore;

use crate::CREATE;
use crate::access::{Need, reach};
use crate::bundle;
use crate::domain::{
    CHECKS, FileName, Lab, LabId, LabSlug, LabTitle, Summary, VersionNumber,
    ensure_bundle_complete, for_students,
};
use crate::error::LabError;
use crate::experiments::store as experiment_store;
use crate::experiments::{self, ChangeNotice};
use crate::service::{create_lab, queue_grading, reached_lab};
use crate::store::{self, stored_number};
use crate::team::Acting;

pub struct Copy<'a> {
    pub slug: &'a str,
    pub title: &'a str,
}

pub async fn copy_lab(
    state: &PluginState,
    blobs: &dyn BlobStore,
    acting: &Acting<'_>,
    (source, number): (LabId, VersionNumber),
    copy: &Copy<'_>,
) -> Result<LabId, LabError> {
    if acting.caller.reach(CREATE).is_none() {
        return Err(LabError::LabNotFound);
    }
    let mut connection = state.db.pool().acquire().await?;
    let source = reached_lab(&mut connection, acting.caller, source, Need::See).await?;
    let version = store::versions(&mut *connection, source.id)
        .await?
        .into_iter()
        .find(|version| version.number == number)
        .ok_or(LabError::VersionNotFound(number.get()))?;
    drop(connection);
    let with_private = reach(acting.caller, source.id, Need::Edit).is_ok();
    let lab = Lab {
        id: LabId::generate(),
        slug: LabSlug::parse(copy.slug)?,
        title: LabTitle::parse(copy.title)?,
        summary: Summary::parse(&source.summary.to_string())?,
    };
    create_lab(state, acting, &lab, &version.manifest, None).await?;
    for name in bundle::files(blobs, source.id, number)
        .await?
        .into_iter()
        .filter(|name| with_private || for_students(name))
    {
        let bytes = bundle::read(blobs, source.id, number, &name).await?;
        bundle::replace(blobs, lab.id, VersionNumber::FIRST, &name, bytes).await?;
    }
    let mut tx = state.db.pool().begin().await?;
    experiments::copy_rows(
        &mut tx,
        blobs,
        (source.id, stored_number(number.get(), "version")?),
        (
            lab.id,
            stored_number(VersionNumber::FIRST.get(), "version")?,
        ),
        (state.clock.now(), with_private),
    )
    .await?;
    tx.commit().await?;
    Ok(lab.id)
}

pub(crate) async fn ensure_tried(
    connection: &mut PgConnection,
    caller: &Caller,
    (lab, version): (LabId, i32),
    acknowledged_untested: bool,
) -> Result<(), LabError> {
    if experiments::count(&mut *connection, lab, version).await? == 0 {
        return Ok(());
    }
    if experiments::trial_passed(&mut *connection, lab, version).await? {
        return Ok(());
    }
    if !acknowledged_untested {
        return Err(LabError::TrialRequired);
    }
    experiment_store::acknowledge_untested(
        &mut *connection,
        (lab, version),
        caller.user().as_uuid(),
    )
    .await?;
    Ok(())
}

pub struct Correction<'a> {
    pub note: &'a str,
    pub acknowledged_untested: bool,
}

pub async fn correct(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    (lab, number): (LabId, VersionNumber),
    correction: &Correction<'_>,
) -> Result<ChangeNotice, LabError> {
    reach(caller, lab, Need::Publish)?;
    let mut tx = state.db.pool().begin().await?;
    store::serialize_publishing(&mut tx).await?;
    let lab = reached_lab(&mut tx, caller, lab, Need::Edit).await?;
    store::lock_version(&mut tx, lab.id, number)
        .await?
        .ok_or(LabError::VersionNotFound(number.get()))?
        .ensure_draft(&lab.slug)?;
    let version = stored_number(number.get(), "version")?;
    let from = experiment_store::latest_published_before(&mut *tx, lab.id, version)
        .await?
        .ok_or(LabError::NothingToCorrect)?;
    ensure_bundle_complete(&bundle::files(blobs, lab.id, number).await?)?;
    ensure_tried(
        &mut tx,
        caller,
        (lab.id, version),
        correction.acknowledged_untested,
    )
    .await?;
    let before = experiments::of_version(&mut *tx, lab.id, from).await?;
    let after = experiments::of_version(&mut *tx, lab.id, version).await?;
    let changes = experiments::changes(&before, &after);
    let now = state.clock.now();
    store::mark_published(&mut *tx, lab.id, number, now).await?;
    let moved = experiment_store::move_assignments(&mut *tx, lab.id, (from, version), now).await?;
    let checks = FileName::parse(CHECKS)?;
    let checks_key = bundle::file_key(lab.id, number, &checks)?.to_string();
    for assignment in &moved {
        queue_grading(
            &mut tx,
            &SetUpGrading {
                assignment: assignment.id,
                lab: lab.id.as_uuid(),
                batch: assignment.cohort_id,
                title: lab.title.to_string(),
                checks_key: checks_key.clone(),
                due_at: assignment.due_at,
                replaces_checks: true,
            },
            &format!("{}:v{version}", assignment.id),
            now,
        )
        .await?;
    }
    let moved =
        i32::try_from(moved.len()).map_err(|_| LabError::StoredValue("moved_assignments"))?;
    experiment_store::insert_change(
        &mut *tx,
        &experiment_store::NewChange {
            lab: lab.id,
            version,
            from_version: from,
            changes: &changes,
            note: correction.note.trim(),
            moved_assignments: moved,
            created_by: caller.user().as_uuid(),
            at: now,
        },
    )
    .await?;
    let notice = experiments::change_notice(&mut *tx, lab.id, version)
        .await?
        .ok_or(LabError::StoredValue("labs_version_changes"))?;
    tx.commit().await?;
    Ok(notice)
}

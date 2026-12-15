use sqlx::PgConnection;
use sqlx::types::Json;
use studio_plugin::{Caller, PluginState};
use studio_ports::blobs::BlobStore;

use crate::CREATE;
use crate::access::{Need, reach};
use crate::bundle;
use crate::domain::{
    Lab, LabId, LabSlug, LabTitle, Summary, VersionNumber, ensure_bundle_complete,
};
use crate::error::LabError;
use crate::experiments::{self, ChangeNotice};
use crate::service::{create_lab, reached_lab};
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
    let lab = Lab {
        id: LabId::generate(),
        slug: LabSlug::parse(copy.slug)?,
        title: LabTitle::parse(copy.title)?,
        summary: Summary::parse(&source.summary.to_string())?,
    };
    create_lab(state, acting, &lab, &version.manifest, None).await?;
    for name in bundle::files(blobs, source.id, number).await? {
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
        state.clock.now(),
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
    sqlx::query(
        "UPDATE labs_versions SET untested_acknowledged_by = $3 \
         WHERE lab_id = $1 AND number = $2 AND published_at IS NULL",
    )
    .bind(lab.as_uuid())
    .bind(version)
    .bind(caller.user().as_uuid())
    .execute(&mut *connection)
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
    let from: Option<i32> = sqlx::query_scalar(
        "SELECT max(number) FROM labs_versions \
         WHERE lab_id = $1 AND number < $2 AND published_at IS NOT NULL",
    )
    .bind(lab.id.as_uuid())
    .bind(version)
    .fetch_one(&mut *tx)
    .await?;
    let from = from.ok_or(LabError::NothingToCorrect)?;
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
    let moved = sqlx::query(
        "UPDATE labs_assignments SET version = $3, updated_at = $4 \
         WHERE lab_id = $1 AND version = $2",
    )
    .bind(lab.id.as_uuid())
    .bind(from)
    .bind(version)
    .bind(now)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let moved = i32::try_from(moved).map_err(|_| LabError::StoredValue("moved_assignments"))?;
    sqlx::query(
        "INSERT INTO labs_version_changes (lab_id, version, from_version, changes, note, \
         moved_assignments, created_by, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(lab.id.as_uuid())
    .bind(version)
    .bind(from)
    .bind(Json(&changes))
    .bind(correction.note.trim())
    .bind(moved)
    .bind(caller.user().as_uuid())
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let notice = experiments::change_notice(&mut *tx, lab.id, version)
        .await?
        .ok_or(LabError::StoredValue("labs_version_changes"))?;
    tx.commit().await?;
    Ok(notice)
}

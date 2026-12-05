use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io;
use std::sync::Arc;

use axum::body::Body;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use studio_plugin::events::NotificationRequested;
use studio_plugin::{Caller, PluginState, Policy, PolicyField, UserId};
use studio_ports::roster::{BatchId, PersonId, Roster};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::config::{Settings, gib_bytes};
use crate::domain::{
    self, Kind, MAX_DESCRIPTION_CHARS, MAX_LICENCE_CHARS, MAX_NAME_CHARS, MAX_REASON_CHARS,
    MAX_SOURCE_CHARS, Viewer, Visibility,
};
use crate::drive::Linked;
use crate::error::DatasetsError;
use crate::files::{Received, RelativePath, Shelf};
use crate::preview::{self, Preview};
use crate::store::{self, EntryRow, NewEntry, NewVersion, RequestRow};
use crate::sync::{self as rules, SyncStatus, Target as Place, Targets};
use crate::syncing::{self, Mirror};
use crate::view::{
    AidaptivChoice, BatchView, DatasetDetail, DatasetView, DecisionDraft, DetailsDraft,
    HistoryView, PersonUsageView, RequestView, Storage, StorageDraft, UploadStarted, UsageList,
    VersionView, YourRights,
};
use crate::{OVERSEE, PUBLISH, STORE_MORE, STUDENTS_SHARE, USE};

pub(crate) type Outcome<T> = Result<T, DatasetsError>;

const STALE_UPLOAD: Duration = Duration::hours(24);
const MAX_BATCHES: usize = 100;
const MAX_REQUEST_GIB: u32 = 1_000;
const MAX_IMAGE_BYTES: u64 = 10 * 1_024 * 1_024;
const SLUG_ATTEMPTS: u32 = 20;
const UPLOAD_GONE: &str =
    "That upload has finished or was cleared after a day. Start the upload again.";

pub(crate) struct Desk {
    pub(crate) settings: Settings,
    pub(crate) shelf: Shelf,
    pub(crate) roster: Arc<dyn Roster>,
    pub(crate) onedrive: Option<Linked>,
    pub(crate) mirror: Option<Mirror>,
    pub(crate) student_quota: PolicyField,
    pub(crate) researcher_quota: PolicyField,
}

pub(crate) struct Details {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) source: String,
    pub(crate) licence: Option<String>,
    pub(crate) kind: Kind,
    pub(crate) personal_data: bool,
    pub(crate) batches: Vec<Uuid>,
}

pub(crate) enum Target<'a> {
    New(&'a Details),
    Named(&'a Details, &'a str),
    Version(Uuid),
}

pub(crate) struct Saved {
    pub(crate) id: Uuid,
    pub(crate) slug: Option<String>,
    pub(crate) version: u32,
    pub(crate) bytes: u64,
    pub(crate) files: u32,
}

pub(crate) struct Space {
    pub(crate) base_gib: u32,
    pub(crate) extra_gib: u32,
    pub(crate) used: u64,
}

impl Space {
    pub(crate) fn limit(&self) -> u64 {
        gib_bytes(self.base_gib).saturating_add(gib_bytes(self.extra_gib))
    }

    pub(crate) fn left(&self) -> u64 {
        self.limit().saturating_sub(self.used)
    }
}

pub(crate) fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

pub(crate) fn count(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

pub(crate) fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn int(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

impl Desk {
    pub(crate) fn base_gib(&self, policy: &Policy, caller: &Caller) -> u32 {
        let field = if caller.holds(STORE_MORE) {
            &self.researcher_quota
        } else {
            &self.student_quota
        };
        u32::try_from(policy.number(field)).unwrap_or(u32::MAX)
    }

    pub(crate) async fn viewer(&self, caller: &Caller) -> Outcome<Viewer> {
        let id = caller.user().as_uuid();
        let batches = self
            .roster
            .batches_of(PersonId::from_uuid(id))
            .await?
            .into_iter()
            .map(BatchId::as_uuid)
            .collect();
        Ok(Viewer {
            id,
            batches,
            moderates: caller.holds(PUBLISH),
        })
    }
}

pub(crate) async fn space_of(
    connection: &mut PgConnection,
    owner: Uuid,
    base_gib: u32,
) -> Outcome<Space> {
    let used = store::used_bytes(&mut *connection, owner).await?;
    let extra = store::extra_gib(&mut *connection, owner).await?;
    Ok(Space {
        base_gib,
        extra_gib: u32::try_from(extra).unwrap_or(u32::MAX),
        used: unsigned(used),
    })
}

async fn caller_space(state: &PluginState, desk: &Desk, caller: &Caller) -> Outcome<Space> {
    let owner = caller.user().as_uuid();
    let base = desk.base_gib(&state.policy(), caller);
    let mut connection = state.db.pool().acquire().await?;
    store::remember_person(&mut *connection, owner, int(base), state.clock.now()).await?;
    space_of(&mut connection, owner, base).await
}

pub(crate) async fn names(state: &PluginState) -> Outcome<HashMap<Uuid, String>> {
    Ok(studio_auth::service::users(state.db.pool())
        .await?
        .into_iter()
        .map(|user| (user.id.as_uuid(), user.display_name))
        .collect())
}

fn name_of(names: &HashMap<Uuid, String>, id: Option<Uuid>) -> String {
    id.and_then(|id| names.get(&id).cloned())
        .unwrap_or_else(|| "A former member".to_owned())
}

async fn audiences(
    connection: &mut PgConnection,
    rows: &[EntryRow],
) -> Outcome<HashMap<Uuid, Vec<Uuid>>> {
    let reva: Vec<Uuid> = rows
        .iter()
        .filter(|row| Kind::parse(&row.kind) == Kind::Reva)
        .map(|row| row.id)
        .collect();
    let mut grouped: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    if reva.is_empty() {
        return Ok(grouped);
    }
    for (dataset, batch) in store::audiences(&mut *connection, &reva).await? {
        grouped.entry(dataset).or_default().push(batch);
    }
    Ok(grouped)
}

fn seen(row: &EntryRow, audience: &HashMap<Uuid, Vec<Uuid>>, viewer: &Viewer) -> bool {
    Visibility {
        owner: row.owner_id,
        kind: Kind::parse(&row.kind),
        hidden: row.hidden_at.is_some(),
        audience: audience.get(&row.id).map_or(&[], Vec::as_slice),
    }
    .seen_by(viewer)
}

async fn batch_names(desk: &Desk, batches: &BTreeSet<Uuid>) -> Outcome<BTreeMap<Uuid, String>> {
    if batches.is_empty() {
        return Ok(BTreeMap::new());
    }
    let ids: Vec<BatchId> = batches.iter().copied().map(BatchId::from_uuid).collect();
    Ok(desk
        .roster
        .batch_names(&ids)
        .await?
        .into_iter()
        .map(|(id, name)| (id.as_uuid(), name))
        .collect())
}

struct Labels<'a> {
    names: &'a HashMap<Uuid, String>,
    batches: &'a BTreeMap<Uuid, String>,
    audiences: &'a HashMap<Uuid, Vec<Uuid>>,
    aidaptiv: bool,
}

fn aidaptiv_open(desk: &Desk, caller: &Caller) -> bool {
    syncing::targets(desk).aidaptiv && caller.holds(STORE_MORE)
}

fn view(row: EntryRow, labels: &Labels<'_>, viewer: &Viewer) -> DatasetView {
    let kind = Kind::parse(&row.kind);
    let mine = row.owner_id == viewer.id;
    let batches = labels
        .audiences
        .get(&row.id)
        .map(|ids| {
            ids.iter()
                .map(|id| BatchView {
                    id: *id,
                    name: labels
                        .batches
                        .get(id)
                        .cloned()
                        .unwrap_or_else(|| "A batch that was removed".to_owned()),
                })
                .collect()
        })
        .unwrap_or_default();
    DatasetView {
        id: row.id,
        notebook_path: format!("~/datasets/{}/", row.slug),
        slug: row.slug,
        name: row.name,
        description: row.description,
        source: row.source,
        licence: row.licence,
        kind,
        personal_data: row.personal_data,
        owner: name_of(labels.names, Some(row.owner_id)),
        you: YourRights {
            mine,
            can_hide: viewer.moderates && kind != Kind::Private,
        },
        hidden: row.hidden_at.is_some(),
        hidden_reason: if mine || viewer.moderates {
            row.hidden_reason
        } else {
            None
        },
        version: row.version.map(count),
        bytes: row.bytes.map_or(0, unsigned),
        files: row.files.map_or(0, count),
        format: row.format,
        in_notebook: row.in_notebook,
        aidaptiv: AidaptivChoice {
            marked: row.in_aidaptiv,
            can_mark: labels.aidaptiv
                && kind == Kind::Shared
                && rules::aidaptiv_allowed(kind, row.hidden_at.is_some()).is_ok(),
        },
        batches,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

pub(crate) async fn list(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
) -> Outcome<Vec<DatasetView>> {
    syncing::ask_for_backfill(state, desk).await;
    let viewer = desk.viewer(caller).await?;
    let mut connection = state.db.pool().acquire().await?;
    let rows = store::visible_candidates(&mut *connection, viewer.id).await?;
    let audiences = audiences(&mut connection, &rows).await?;
    drop(connection);
    let rows: Vec<EntryRow> = rows
        .into_iter()
        .filter(|row| seen(row, &audiences, &viewer))
        .collect();
    let wanted: BTreeSet<Uuid> = audiences.values().flatten().copied().collect();
    let batches = batch_names(desk, &wanted).await?;
    let names = names(state).await?;
    let labels = Labels {
        names: &names,
        batches: &batches,
        audiences: &audiences,
        aidaptiv: aidaptiv_open(desk, caller),
    };
    Ok(rows
        .into_iter()
        .map(|row| view(row, &labels, &viewer))
        .collect())
}

async fn visible_entry(
    state: &PluginState,
    viewer: &Viewer,
    id: Uuid,
) -> Outcome<(EntryRow, HashMap<Uuid, Vec<Uuid>>)> {
    let mut connection = state.db.pool().acquire().await?;
    let row = store::entry(&mut *connection, viewer.id, id)
        .await?
        .ok_or(DatasetsError::NotFound)?;
    let audiences = audiences(&mut connection, std::slice::from_ref(&row)).await?;
    if seen(&row, &audiences, viewer) {
        Ok((row, audiences))
    } else {
        Err(DatasetsError::NotFound)
    }
}

pub(crate) async fn detail(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    id: Uuid,
) -> Outcome<DatasetDetail> {
    let viewer = desk.viewer(caller).await?;
    let (row, audiences) = visible_entry(state, &viewer, id).await?;
    let versions = store::versions(state.db.pool(), id).await?;
    let mine = row.owner_id == viewer.id;
    let names = names(state).await?;
    let history = if mine || viewer.moderates {
        store::audit_of(state.db.pool(), id)
            .await?
            .into_iter()
            .map(|audit| HistoryView {
                action: audit.action,
                reason: audit.reason,
                by: name_of(&names, audit.actor_id),
                at: audit.at,
            })
            .collect()
    } else {
        Vec::new()
    };
    let wanted: BTreeSet<Uuid> = audiences.values().flatten().copied().collect();
    let batches = batch_names(desk, &wanted).await?;
    let labels = Labels {
        names: &names,
        batches: &batches,
        audiences: &audiences,
        aidaptiv: aidaptiv_open(desk, caller),
    };
    let looks_after = mine || caller.holds(OVERSEE);
    let syncs = store::syncs_of(state.db.pool(), id).await?;
    let mut statuses = syncing::views(&syncs, looks_after);
    let newest = row.version;
    let shown_in_aidaptiv = looks_after || row.in_aidaptiv || Kind::parse(&row.kind) == Kind::Reva;
    let can_retry_sync = looks_after
        && statuses
            .values()
            .any(|status| status.status == SyncStatus::Failed);
    let gpu = newest
        .and_then(|newest| statuses.get(&(Place::Cluster, newest)).cloned())
        .filter(|_| looks_after);
    let aidaptiv = newest
        .and_then(|newest| statuses.remove(&(Place::Aidaptiv, newest)))
        .filter(|_| shown_in_aidaptiv);
    Ok(DatasetDetail {
        dataset: view(row, &labels, &viewer),
        versions: versions
            .into_iter()
            .map(|version| VersionView {
                gpu: statuses
                    .get(&(Place::Cluster, version.version))
                    .cloned()
                    .filter(|_| looks_after),
                version: count(version.version),
                bytes: unsigned(version.bytes),
                files: count(version.files),
                format: version.format,
                origin: version.origin,
                created_at: version.created_at,
            })
            .collect(),
        history,
        gpu,
        aidaptiv,
        can_retry_sync,
    })
}

async fn version_folder(state: &PluginState, id: Uuid, version: Option<u32>) -> Outcome<String> {
    let versions = store::versions(state.db.pool(), id).await?;
    let chosen = match version {
        Some(wanted) => versions
            .into_iter()
            .find(|row| count(row.version) == wanted),
        None => versions.into_iter().next(),
    };
    chosen.map(|row| row.folder).ok_or_else(|| {
        DatasetsError::Invalid("This dataset has no version with that number.".to_owned())
    })
}

pub(crate) async fn preview(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    id: Uuid,
    version: Option<u32>,
) -> Outcome<Preview> {
    let viewer = desk.viewer(caller).await?;
    visible_entry(state, &viewer, id).await?;
    let folder = desk
        .shelf
        .folder(&version_folder(state, id, version).await?);
    let files = desk.shelf.listing(folder.clone()).await?;
    tokio::task::spawn_blocking(move || preview::preview(&folder, &files))
        .await
        .map_err(|error| DatasetsError::Files(io::Error::other(error)))
}

pub(crate) async fn image(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    id: Uuid,
    version: u32,
    name: &str,
) -> Outcome<(&'static str, Vec<u8>)> {
    let viewer = desk.viewer(caller).await?;
    visible_entry(state, &viewer, id).await?;
    let path = RelativePath::new(name).ok_or(DatasetsError::NotFound)?;
    let content_type = preview::image_type(path.as_str()).ok_or(DatasetsError::NotFound)?;
    let folder = desk
        .shelf
        .folder(&version_folder(state, id, Some(version)).await?);
    match desk
        .shelf
        .read_small(folder.join(path.as_str()), MAX_IMAGE_BYTES)
        .await
    {
        Ok(Some(bytes)) => Ok((content_type, bytes)),
        Ok(None) => Err(DatasetsError::NotFound),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(DatasetsError::NotFound),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn checked(draft: DetailsDraft, caller: &Caller, policy: &Policy) -> Outcome<Details> {
    let invalid = DatasetsError::Invalid;
    let name = domain::bounded(
        &domain::clean_text(&draft.name),
        "name",
        MAX_NAME_CHARS,
        true,
    )
    .map_err(invalid)?;
    let description = domain::bounded(
        &draft.description,
        "description",
        MAX_DESCRIPTION_CHARS,
        false,
    )
    .map_err(invalid)?;
    let source =
        domain::bounded(&draft.source, "source", MAX_SOURCE_CHARS, false).map_err(invalid)?;
    let licence = match draft.licence {
        Some(licence) => {
            let licence =
                domain::bounded(&licence, "licence", MAX_LICENCE_CHARS, false).map_err(invalid)?;
            (!licence.is_empty()).then_some(licence)
        }
        None => None,
    };
    if draft.kind == Kind::Reva && !caller.holds(PUBLISH) {
        return Err(DatasetsError::NotAllowed(
            "Only faculty and admins can add Shared (REVA) datasets. Choose Mine: private or Mine: shared instead."
                .to_owned(),
        ));
    }
    if draft.kind == Kind::Shared && !caller.holds(STORE_MORE) && !policy.flag(&STUDENTS_SHARE) {
        return Err(DatasetsError::NotAllowed(
            "Your administrator has turned off sharing for students. Choose Mine: private instead."
                .to_owned(),
        ));
    }
    domain::check_sharing(draft.kind, draft.personal_data, licence.as_deref())
        .map_err(|refusal| DatasetsError::Refused(refusal.to_string()))?;
    let batches: BTreeSet<Uuid> = if draft.kind == Kind::Reva {
        draft.batch_ids.into_iter().collect()
    } else {
        BTreeSet::new()
    };
    if batches.len() > MAX_BATCHES {
        return Err(DatasetsError::Invalid(format!(
            "Choose at most {MAX_BATCHES} batches, or none to show the dataset to everyone."
        )));
    }
    Ok(Details {
        name,
        description,
        source,
        licence,
        kind: draft.kind,
        personal_data: draft.personal_data,
        batches: batches.into_iter().collect(),
    })
}

async fn insert_with_slug(
    transaction: &mut Transaction<'_, Postgres>,
    id: Uuid,
    owner: Uuid,
    details: &Details,
    at: OffsetDateTime,
) -> Outcome<String> {
    let stem = domain::slug_stem(&details.name);
    let simple = id.simple().to_string();
    let fallback = format!("{stem}-{}", simple.get(..8).unwrap_or(&simple));
    let candidates = (1..=SLUG_ATTEMPTS)
        .map(|attempt| domain::slug_candidate(&stem, attempt))
        .chain(std::iter::once(fallback));
    for slug in candidates {
        let entry = NewEntry {
            id,
            slug: &slug,
            owner,
            kind: details.kind.as_str(),
            name: &details.name,
            description: &details.description,
            source: &details.source,
            licence: details.licence.as_deref(),
            personal_data: details.personal_data,
            at,
        };
        if store::insert_entry(&mut **transaction, &entry).await? {
            return Ok(slug);
        }
    }
    Err(DatasetsError::Refused(
        "A short name for this dataset could not be found. Try a different name.".to_owned(),
    ))
}

pub(crate) async fn save_upload(
    state: &PluginState,
    desk: &Desk,
    owner: Uuid,
    upload: Uuid,
    target: Target<'_>,
) -> Outcome<Saved> {
    save_staged(
        state.db.pool(),
        &desk.shelf,
        syncing::targets(desk),
        state.clock.now(),
        owner,
        upload,
        target,
    )
    .await
}

pub(crate) async fn save_staged(
    pool: &PgPool,
    shelf: &Shelf,
    copies: Targets,
    now: OffsetDateTime,
    owner: Uuid,
    upload: Uuid,
    target: Target<'_>,
) -> Outcome<Saved> {
    let staged_row = store::upload(pool, upload).await?;
    if staged_row.as_ref().is_none_or(|row| row.owner_id != owner) {
        return Err(DatasetsError::Invalid(UPLOAD_GONE.to_owned()));
    }
    let origin = staged_row.map_or_else(|| "upload".to_owned(), |row| row.origin);
    let staged = match shelf.listing(shelf.staging(upload)).await {
        Ok(staged) => staged,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error.into()),
    };
    if staged.is_empty() {
        return Err(DatasetsError::Invalid(
            "Add at least one file before saving the dataset.".to_owned(),
        ));
    }
    let bytes: u64 = staged.iter().map(|file| file.bytes).sum();
    let files = u32::try_from(staged.len()).unwrap_or(u32::MAX);
    let format = preview::format_of(&staged).as_str();
    let mut transaction = pool.begin().await?;
    let (id, version, slug) = match target {
        Target::New(details) => {
            let id = Uuid::now_v7();
            let slug = insert_with_slug(&mut transaction, id, owner, details, now).await?;
            if !details.batches.is_empty() {
                store::set_batches(&mut *transaction, id, &details.batches).await?;
            }
            (id, 1, Some(slug))
        }
        Target::Named(details, slug) => {
            let id = Uuid::now_v7();
            let entry = NewEntry {
                id,
                slug,
                owner,
                kind: details.kind.as_str(),
                name: &details.name,
                description: &details.description,
                source: &details.source,
                licence: details.licence.as_deref(),
                personal_data: details.personal_data,
                at: now,
            };
            if !store::insert_entry(&mut *transaction, &entry).await? {
                return Err(DatasetsError::Refused(format!(
                    "A dataset called {slug} is already in the library."
                )));
            }
            (id, 1, Some((*slug).to_owned()))
        }
        Target::Version(id) => {
            match store::lock_entry(&mut *transaction, id).await? {
                None => return Err(DatasetsError::NotFound),
                Some(found) if found != owner => {
                    return Err(DatasetsError::NotAllowed(
                        "Only the person who added this dataset can add a new version.".to_owned(),
                    ));
                }
                Some(_) => {}
            }
            (id, store::next_version(&mut *transaction, id).await?, None)
        }
    };
    let folder = format!("{id}/v{version}");
    store::insert_version(
        &mut *transaction,
        &NewVersion {
            dataset: id,
            version,
            folder: &folder,
            bytes: signed(bytes),
            files: int(files),
            format,
            origin: &origin,
            by: owner,
            at: now,
        },
    )
    .await?;
    store::delete_upload(&mut *transaction, upload).await?;
    syncing::reconcile(&mut transaction, copies, id, now).await?;
    shelf.settle(upload, &folder).await?;
    if let Err(error) = transaction.commit().await {
        if let Err(undo) = shelf.unsettle(upload, &folder).await {
            tracing::warn!(%upload, error = %undo, "an upload could not be moved back after a failed save");
        }
        return Err(error.into());
    }
    Ok(Saved {
        id,
        slug,
        version: count(version),
        bytes,
        files,
    })
}

pub(crate) async fn update(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    id: Uuid,
    draft: DetailsDraft,
) -> Outcome<()> {
    let details = checked(draft, caller, &state.policy())?;
    let mut transaction = state.db.pool().begin().await?;
    owned(&mut transaction, id, caller).await?;
    store::update_entry(
        &mut *transaction,
        &store::EntryChange {
            id,
            kind: details.kind.as_str(),
            name: &details.name,
            description: &details.description,
            source: &details.source,
            licence: details.licence.as_deref(),
            personal_data: details.personal_data,
            at: state.clock.now(),
        },
    )
    .await?;
    if details.kind == Kind::Reva {
        store::set_batches(&mut *transaction, id, &details.batches).await?;
    } else {
        store::clear_batches(&mut *transaction, id).await?;
    }
    syncing::reconcile(
        &mut transaction,
        syncing::targets(desk),
        id,
        state.clock.now(),
    )
    .await?;
    transaction.commit().await?;
    Ok(())
}

async fn owned(
    transaction: &mut Transaction<'_, Postgres>,
    id: Uuid,
    caller: &Caller,
) -> Outcome<()> {
    match store::lock_entry(&mut **transaction, id).await? {
        None => Err(DatasetsError::NotFound),
        Some(owner) if owner == caller.user().as_uuid() => Ok(()),
        Some(_) => Err(DatasetsError::NotAllowed(
            "Only the person who added this dataset can change or delete it.".to_owned(),
        )),
    }
}

pub(crate) async fn delete(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    id: Uuid,
) -> Outcome<()> {
    let mut transaction = state.db.pool().begin().await?;
    owned(&mut transaction, id, caller).await?;
    store::delete_entry(&mut *transaction, id).await?;
    syncing::reconcile(
        &mut transaction,
        syncing::targets(desk),
        id,
        state.clock.now(),
    )
    .await?;
    transaction.commit().await?;
    if let Err(error) = desk.shelf.remove_dataset(id).await {
        tracing::warn!(dataset = %id, %error, "a deleted dataset's files could not be removed");
    }
    Ok(())
}

pub(crate) async fn set_hidden(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    id: Uuid,
    reason: &str,
    hide: bool,
) -> Outcome<()> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(DatasetsError::Invalid(
            "Say why, so the owner and other staff understand.".to_owned(),
        ));
    }
    let reason = domain::bounded(reason, "reason", MAX_REASON_CHARS, true)
        .map_err(DatasetsError::Invalid)?;
    let by = caller.user().as_uuid();
    let mut transaction = state.db.pool().begin().await?;
    store::lock_entry(&mut *transaction, id)
        .await?
        .ok_or(DatasetsError::NotFound)?;
    let row = store::entry(&mut *transaction, by, id)
        .await?
        .ok_or(DatasetsError::NotFound)?;
    if Kind::parse(&row.kind) == Kind::Private && row.owner_id != by {
        return Err(DatasetsError::NotFound);
    }
    if Kind::parse(&row.kind) == Kind::Private {
        return Err(DatasetsError::Refused(
            "Private datasets are only seen by their owner, so there is nothing to hide."
                .to_owned(),
        ));
    }
    if row.hidden_at.is_some() == hide {
        return Err(DatasetsError::Refused(if hide {
            "This dataset is already hidden.".to_owned()
        } else {
            "This dataset is not hidden.".to_owned()
        }));
    }
    let now = state.clock.now();
    store::set_hidden(
        &mut *transaction,
        id,
        by,
        hide.then_some(reason.as_str()),
        now,
    )
    .await?;
    store::insert_audit(
        &mut *transaction,
        id,
        by,
        if hide { "hidden" } else { "shown" },
        &reason,
        now,
    )
    .await?;
    syncing::reconcile(&mut transaction, syncing::targets(desk), id, now).await?;
    transaction.commit().await?;
    Ok(())
}

pub(crate) async fn set_in_aidaptiv(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    id: Uuid,
    wanted: bool,
) -> Outcome<()> {
    if !syncing::targets(desk).aidaptiv {
        return Err(DatasetsError::Refused(
            "Copying datasets to aiDAPTIV is not turned on for this studio.".to_owned(),
        ));
    }
    let person = caller.user().as_uuid();
    let now = state.clock.now();
    if wanted {
        let viewer = desk.viewer(caller).await?;
        let (row, _) = visible_entry(state, &viewer, id).await?;
        rules::aidaptiv_allowed(Kind::parse(&row.kind), row.hidden_at.is_some())
            .map_err(|refusal| DatasetsError::Refused(refusal.to_string()))?;
        if row.version.is_none() {
            return Err(DatasetsError::Refused(
                "This dataset has no files yet.".to_owned(),
            ));
        }
    }
    let mut transaction = state.db.pool().begin().await?;
    if wanted {
        store::mark_for_aidaptiv(&mut *transaction, person, id, now).await?;
    } else {
        store::unmark_for_aidaptiv(&mut *transaction, person, id).await?;
    }
    syncing::reconcile(&mut transaction, syncing::targets(desk), id, now).await?;
    transaction.commit().await?;
    Ok(())
}

pub(crate) async fn retry_sync(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    id: Uuid,
) -> Outcome<()> {
    let viewer = desk.viewer(caller).await?;
    let (row, _) = visible_entry(state, &viewer, id).await?;
    if row.owner_id != viewer.id && !caller.holds(OVERSEE) {
        return Err(DatasetsError::NotAllowed(
            "Only the person who added this dataset, or an admin, can try its copy again."
                .to_owned(),
        ));
    }
    syncing::retry(state, desk, id).await
}

pub(crate) async fn set_in_notebook(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    id: Uuid,
    wanted: bool,
) -> Outcome<()> {
    let owner = caller.user().as_uuid();
    if !wanted {
        store::remove_from_notebook(state.db.pool(), owner, id).await?;
        return Ok(());
    }
    let viewer = desk.viewer(caller).await?;
    let (row, _) = visible_entry(state, &viewer, id).await?;
    if row.version.is_none() {
        return Err(DatasetsError::Refused(
            "This dataset has no files yet.".to_owned(),
        ));
    }
    store::add_to_notebook(state.db.pool(), owner, id, state.clock.now()).await?;
    Ok(())
}

pub(crate) async fn sweep_stale_uploads(state: &PluginState, desk: &Desk) -> Outcome<()> {
    let expired =
        store::take_stale_uploads(state.db.pool(), state.clock.now() - STALE_UPLOAD).await?;
    for upload in expired {
        if let Err(error) = desk.shelf.discard(upload).await {
            tracing::warn!(%upload, %error, "an old upload's files could not be removed");
        }
    }
    Ok(())
}

pub(crate) async fn start_upload(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
) -> Outcome<UploadStarted> {
    sweep_stale_uploads(state, desk).await?;
    let space = caller_space(state, desk, caller).await?;
    if space.left() == 0 {
        return Err(DatasetsError::TooLarge(format!(
            "You have used all {} of your dataset storage. Delete a dataset you no longer need, or ask for more storage.",
            domain::size_text(space.limit())
        )));
    }
    let id = Uuid::now_v7();
    store::insert_upload(
        state.db.pool(),
        id,
        caller.user().as_uuid(),
        "upload",
        state.clock.now(),
    )
    .await?;
    desk.shelf.open_staging(id).await?;
    Ok(UploadStarted {
        id,
        left_bytes: space.left(),
        max_file_bytes: desk.settings.max_file_bytes,
    })
}

pub(crate) fn too_large(space_left: u64, max_file: u64) -> DatasetsError {
    if max_file <= space_left {
        DatasetsError::TooLarge(format!(
            "Each file can be at most {}. Split the file into smaller parts.",
            domain::size_text(max_file)
        ))
    } else {
        DatasetsError::TooLarge(format!(
            "This needs more space than you have left ({}). Delete a dataset you no longer need, or ask for more storage.",
            domain::size_text(space_left)
        ))
    }
}

pub(crate) async fn receive_file(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    upload: Uuid,
    name: &str,
    declared: Option<u64>,
    body: Body,
) -> Outcome<u64> {
    let owner = caller.user().as_uuid();
    let row = store::upload(state.db.pool(), upload).await?;
    if row.is_none_or(|row| row.owner_id != owner) {
        return Err(DatasetsError::Invalid(UPLOAD_GONE.to_owned()));
    }
    let path = RelativePath::new(name).ok_or_else(|| {
        DatasetsError::Invalid(format!(
            "{name} is not a usable file name. Rename it without a leading dot, backslash or colon."
        ))
    })?;
    let space = caller_space(state, desk, caller).await?;
    let cap = desk.settings.max_file_bytes.min(space.left());
    if declared.is_some_and(|declared| declared > cap) {
        return Err(too_large(space.left(), desk.settings.max_file_bytes));
    }
    let received = desk
        .shelf
        .receive(upload, &path, body.into_data_stream(), cap)
        .await;
    let bytes = match received {
        Ok(bytes) => bytes,
        Err(Received::TooLarge { .. }) => {
            return Err(too_large(space.left(), desk.settings.max_file_bytes));
        }
        Err(Received::Duplicate(name)) => {
            return Err(DatasetsError::Refused(format!(
                "A file named {name} is already in this upload."
            )));
        }
        Err(Received::Interrupted(_)) => {
            return Err(DatasetsError::Invalid(
                "The file stopped arriving part-way. Try the upload again.".to_owned(),
            ));
        }
        Err(Received::Io(error)) => return Err(error.into()),
    };
    store::grow_upload(state.db.pool(), upload, signed(bytes)).await?;
    Ok(bytes)
}

pub(crate) async fn discard_upload(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    upload: Uuid,
) -> Outcome<()> {
    let row = store::upload(state.db.pool(), upload).await?;
    if row.is_some_and(|row| row.owner_id == caller.user().as_uuid()) {
        store::delete_upload(state.db.pool(), upload).await?;
        desk.shelf.discard(upload).await?;
    }
    Ok(())
}

fn request_view(
    row: RequestRow,
    names: &HashMap<Uuid, String>,
    used: u64,
    limit: u64,
) -> RequestView {
    RequestView {
        id: row.id,
        person: name_of(names, Some(row.owner_id)),
        requested_gib: count(row.requested_gib),
        reason: row.reason,
        status: row.status,
        granted_gib: row.granted_gib.map(count),
        note: row.decision_note,
        used_bytes: used,
        limit_bytes: limit,
        created_at: row.created_at,
        decided_at: row.decided_at,
    }
}

pub(crate) async fn storage(state: &PluginState, desk: &Desk, caller: &Caller) -> Outcome<Storage> {
    let space = caller_space(state, desk, caller).await?;
    let names = names(state).await?;
    let requests = store::requests_of(state.db.pool(), caller.user().as_uuid())
        .await?
        .into_iter()
        .map(|row| request_view(row, &names, space.used, space.limit()))
        .collect();
    Ok(Storage {
        used_bytes: space.used,
        limit_bytes: space.limit(),
        base_gib: space.base_gib,
        extra_gib: space.extra_gib,
        max_file_bytes: desk.settings.max_file_bytes.min(space.left()),
        requests,
    })
}

pub(crate) async fn request_storage(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    draft: StorageDraft,
) -> Outcome<Uuid> {
    if draft.gib == 0 || draft.gib > MAX_REQUEST_GIB {
        return Err(DatasetsError::Invalid(format!(
            "Ask for between 1 and {MAX_REQUEST_GIB} GB."
        )));
    }
    let reason = draft.reason.trim();
    if reason.is_empty() {
        return Err(DatasetsError::Invalid(
            "Say what the extra space is for, so the admin can decide quickly.".to_owned(),
        ));
    }
    let reason = domain::bounded(reason, "reason", MAX_REASON_CHARS, true)
        .map_err(DatasetsError::Invalid)?;
    caller_space(state, desk, caller).await?;
    match store::insert_request(
        state.db.pool(),
        caller.user().as_uuid(),
        int(draft.gib),
        &reason,
        state.clock.now(),
    )
    .await
    {
        Ok(id) => Ok(id),
        Err(error) if store::is_second_open_request(&error) => Err(DatasetsError::Refused(
            "You already have a storage request waiting. An admin will answer it soon.".to_owned(),
        )),
        Err(error) => Err(error.into()),
    }
}

async fn usage_by_person(state: &PluginState) -> Outcome<HashMap<Uuid, (u64, u64, u32)>> {
    Ok(store::people_usage(state.db.pool())
        .await?
        .into_iter()
        .map(|person| {
            let base = u32::try_from(person.base_gib).unwrap_or(0);
            let extra = u32::try_from(person.extra_gib).unwrap_or(u32::MAX);
            let limit = gib_bytes(base).saturating_add(gib_bytes(extra));
            (
                person.owner_id,
                (
                    unsigned(person.used),
                    limit,
                    u32::try_from(person.datasets).unwrap_or(u32::MAX),
                ),
            )
        })
        .collect())
}

pub(crate) async fn requests(state: &PluginState) -> Outcome<Vec<RequestView>> {
    let names = names(state).await?;
    let usage = usage_by_person(state).await?;
    Ok(store::open_and_recent_requests(state.db.pool())
        .await?
        .into_iter()
        .map(|row| {
            let (used, limit, _) = usage.get(&row.owner_id).copied().unwrap_or_default();
            request_view(row, &names, used, limit)
        })
        .collect())
}

const STORAGE_DECIDED_TOPIC: &str = "datasets.storage_decided";

pub(crate) async fn decide(
    state: &PluginState,
    caller: &Caller,
    id: Uuid,
    approve: bool,
    draft: DecisionDraft,
) -> Outcome<()> {
    if draft
        .gib
        .is_some_and(|gib| gib == 0 || gib > MAX_REQUEST_GIB)
    {
        return Err(DatasetsError::Invalid(format!(
            "Grant between 1 and {MAX_REQUEST_GIB} GB."
        )));
    }
    let note = draft
        .note
        .map(|note| domain::bounded(&note, "note", MAX_REASON_CHARS, false))
        .transpose()
        .map_err(DatasetsError::Invalid)?
        .filter(|note| !note.is_empty());
    let decided = store::decide_request(
        state.db.pool(),
        id,
        approve,
        draft.gib.map(int),
        caller.user().as_uuid(),
        note.as_deref(),
        state.clock.now(),
    )
    .await?;
    if decided {
        if let Some((owner, granted)) = store::decided_request(state.db.pool(), id).await? {
            state.publish(&NotificationRequested {
                recipient: UserId::from_uuid(owner),
                topic: STORAGE_DECIDED_TOPIC,
                reference: id.to_string(),
                facts: BTreeMap::from([
                    (
                        "decision",
                        if approve { "approved" } else { "declined" }.to_owned(),
                    ),
                    (
                        "extra",
                        granted
                            .filter(|_| approve)
                            .map(|gib| format!("You have {gib} GB more to keep datasets in."))
                            .unwrap_or_default(),
                    ),
                    ("note", note.unwrap_or_default()),
                ]),
            });
        }
        Ok(())
    } else {
        Err(DatasetsError::Refused(
            "This request has already been answered.".to_owned(),
        ))
    }
}

pub(crate) async fn usage(state: &PluginState, desk: &Desk) -> Outcome<UsageList> {
    let names = names(state).await?;
    let mut usage = usage_by_person(state).await?;
    let roles = studio_auth::roles::roles(state.db.pool()).await?;
    let granting = |permission: &str| -> Vec<String> {
        roles
            .iter()
            .filter(|role| role.permissions.iter().any(|held| held == permission))
            .map(|role| role.key.as_str().to_owned())
            .collect()
    };
    let users = granting(USE.name());
    let more = granting(STORE_MORE.name());
    let policy = state.policy();
    for user in studio_auth::service::users(state.db.pool()).await? {
        if user.disabled_at.is_some() {
            continue;
        }
        let holds = |keys: &[String]| {
            user.roles
                .iter()
                .any(|role| keys.iter().any(|key| key == role.key.as_str()))
        };
        if !holds(&users) {
            continue;
        }
        let quota = if holds(&more) {
            &desk.researcher_quota
        } else {
            &desk.student_quota
        };
        let base = u32::try_from(policy.number(quota)).unwrap_or(u32::MAX);
        usage
            .entry(user.id.as_uuid())
            .or_insert((0, gib_bytes(base), 0));
    }
    let mut people: Vec<PersonUsageView> = usage
        .into_iter()
        .map(|(person, (used, limit, datasets))| PersonUsageView {
            person_id: person,
            name: name_of(&names, Some(person)),
            used_bytes: used,
            limit_bytes: limit,
            datasets,
        })
        .collect();
    people.sort_by(|left, right| {
        right
            .used_bytes
            .cmp(&left.used_bytes)
            .then_with(|| left.name.cmp(&right.name))
    });
    Ok(UsageList {
        total_bytes: people.iter().map(|person| person.used_bytes).sum(),
        people,
    })
}

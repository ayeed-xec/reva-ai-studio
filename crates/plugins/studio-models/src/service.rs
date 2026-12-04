use std::collections::BTreeMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use studio_auth::secret::{SecretSource, SecretString};
use studio_compute::provider::ComputeProvider;
use studio_plugin::events::NotificationRequested;
use studio_plugin::{Caller, PluginState, PolicyField, UserId};
use studio_ports::inference::InferenceBackend;
use uuid::Uuid;

use crate::booking::Bookings;
use crate::config::Settings;
use crate::domain::{self, MAX_NAME_CHARS, ModelState, Source, Space};
use crate::error::ModelsError;
use crate::files::check::{self, Check, Inspection, Limits, ModelFile};
use crate::files::hub::{Hub, Repository, Revision};
use crate::files::shelf::{ModelPath, Received, Shelf};
use crate::store::{self, EntryRow, NewEntry, NewEvent};
use crate::view::{
    BookingView, EventView, FileView, ModelDetail, ModelList, ModelSummary, NewModel, Storage,
};
use crate::{REVIEW, STUDENT_PUBLISHING, download, engine, publish};

pub(crate) const GIB: u64 = 1_024 * 1_024 * 1_024;
pub(crate) const OUTBOUND_TIMEOUT: Duration = Duration::from_secs(15);
pub(crate) const ENDPOINT: &str = "/api/gateway/v1";
const MAX_FILES: usize = 2_000;
const MAX_TOKEN_CHARS: usize = 400;
const DECIDED_TOPIC: &str = "models.request_decided";

pub(crate) struct Desk {
    pub(crate) settings: Settings,
    pub(crate) shelf: Shelf,
    pub(crate) hub: Hub,
    pub(crate) compute: Arc<dyn ComputeProvider>,
    pub(crate) bookings: Arc<dyn Bookings>,
    pub(crate) secrets: Arc<dyn SecretSource>,
    pub(crate) inference: Arc<dyn InferenceBackend>,
    pub(crate) quota: PolicyField,
    pub(crate) largest: PolicyField,
}

pub(crate) fn token_name(owner: Uuid) -> String {
    format!("models.hf_token.{}", owner.simple())
}

pub(crate) async fn within<T, E: Into<ModelsError>>(
    work: impl Future<Output = Result<T, E>>,
) -> Result<T, ModelsError> {
    tokio::time::timeout(OUTBOUND_TIMEOUT, work)
        .await
        .map_err(|_| ModelsError::TimedOut)?
        .map_err(Into::into)
}

pub(crate) fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

pub(crate) fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn gib_policy(state: &PluginState, field: &PolicyField) -> u64 {
    unsigned(state.policy().number(field)).saturating_mul(GIB)
}

pub(crate) fn limits(state: &PluginState, desk: &Desk) -> Limits {
    Limits {
        max_bytes: gib_policy(state, &desk.largest),
        gpu_gib: desk.settings.share_gib,
    }
}

pub(crate) async fn owned(
    state: &PluginState,
    caller: &Caller,
    model: Uuid,
) -> Result<EntryRow, ModelsError> {
    store::entry(state.db.pool(), model)
        .await?
        .filter(|entry| entry.owner_id == caller.user().as_uuid())
        .ok_or(ModelsError::NotFound)
}

pub(crate) async fn record(
    state: &PluginState,
    model: Uuid,
    request: Option<Uuid>,
    actor: Option<Uuid>,
    action: &str,
    detail: &str,
) -> Result<(), ModelsError> {
    store::insert_event(
        state.db.pool(),
        &NewEvent {
            model,
            request,
            actor,
            action,
            detail,
            at: state.clock.now(),
        },
    )
    .await?;
    Ok(())
}

pub(crate) struct Decision<'a> {
    pub(crate) owner: Uuid,
    pub(crate) reference: Uuid,
    pub(crate) model: &'a str,
    pub(crate) verdict: &'a str,
    pub(crate) detail: String,
}

pub(crate) fn notify(state: &PluginState, decision: Decision<'_>) {
    state.publish(&NotificationRequested {
        recipient: UserId::from_uuid(decision.owner),
        topic: DECIDED_TOPIC,
        reference: decision.reference.to_string(),
        facts: BTreeMap::from([
            ("model", decision.model.to_owned()),
            ("decision", decision.verdict.to_owned()),
            ("detail", decision.detail),
        ]),
    });
}

async fn storage(state: &PluginState, desk: &Desk, owner: Uuid) -> Result<Storage, ModelsError> {
    Ok(Storage {
        used: unsigned(store::used_bytes(state.db.pool(), owner).await?),
        quota: gib_policy(state, &desk.quota),
        largest: gib_policy(state, &desk.largest),
    })
}

pub(crate) fn summary(entry: &EntryRow) -> ModelSummary {
    ModelSummary {
        id: entry.id,
        name: entry.name.clone(),
        served_name: domain::private_name(&entry.slug),
        source: entry.source,
        repository: entry.repository.clone(),
        state: entry.state,
        problem: entry.problem.clone(),
        bytes: unsigned(entry.bytes),
        gpu_gib: entry.gpu_gib.and_then(|gib| u32::try_from(gib).ok()),
        engine: None,
        request: None,
        created_at: entry.created_at,
    }
}

pub(crate) async fn list(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
) -> Result<ModelList, ModelsError> {
    let owner = caller.user().as_uuid();
    let now = state.clock.now();
    let engines = engine::observed_of(state.db.pool(), desk, owner, now).await?;
    let requests = store::requests_of(state.db.pool(), owner).await?;
    let models = store::entries_of(state.db.pool(), owner)
        .await?
        .iter()
        .map(|entry| {
            let mut model = summary(entry);
            model.engine = engines
                .iter()
                .find(|engine| engine.model_id == entry.id && engine.state.live())
                .map(engine::view);
            model.request = requests
                .iter()
                .find(|request| request.model_id == entry.id)
                .map(|request| publish::view(desk, request));
            model
        })
        .collect();
    let bookings = within(desk.bookings.active_for(caller.user(), now))
        .await?
        .into_iter()
        .map(|booking| BookingView {
            id: booking.id,
            slice: booking.slice,
            memory_gib: booking.memory_gib.get(),
            starts_at: booking.starts_at,
            ends_at: booking.ends_at,
        })
        .collect();
    Ok(ModelList {
        models,
        storage: storage(state, desk, owner).await?,
        has_token: within(desk.secrets.stamp(&token_name(owner)))
            .await?
            .is_some(),
        bookings,
        student_publishing: state.policy().flag(&STUDENT_PUBLISHING) || caller.holds(REVIEW),
        endpoint: ENDPOINT.to_owned(),
    })
}

pub(crate) async fn detail(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    model: Uuid,
) -> Result<ModelDetail, ModelsError> {
    let entry = owned(state, caller, model).await?;
    let pool = state.db.pool();
    let engines = engine::observed_of(pool, desk, entry.owner_id, state.clock.now()).await?;
    let mut rows = Vec::new();
    for row in store::requests_of_model(pool, model).await? {
        rows.push(publish::observed(state, desk, row).await);
    }
    let requests: Vec<_> = rows
        .iter()
        .map(|request| publish::view(desk, request))
        .collect();
    let files = store::files_of(pool, model)
        .await?
        .into_iter()
        .map(|file| FileView {
            path: file.path,
            bytes: unsigned(file.bytes),
            received: unsigned(file.received),
        })
        .collect();
    let events = store::events_of(pool, model)
        .await?
        .into_iter()
        .map(|event| EventView {
            action: event.action,
            detail: event.detail,
            by_owner: event.actor_id == Some(entry.owner_id),
            at: event.at,
        })
        .collect();
    let mut summary = summary(&entry);
    summary.engine = engines
        .iter()
        .find(|engine| engine.model_id == entry.id && engine.state.live())
        .map(engine::view);
    summary.request = rows.first().map(|request| publish::view(desk, request));
    Ok(ModelDetail {
        summary,
        revision: entry.revision.clone(),
        architecture: entry.architecture.clone(),
        checks: entry.checks.0.clone(),
        files,
        requests,
        events,
    })
}

fn uploaded_files(draft: &NewModel) -> Result<Vec<ModelFile>, ModelsError> {
    if draft.files.is_empty() || draft.files.len() > MAX_FILES {
        return Err(ModelsError::Invalid(format!(
            "Choose the model's folder: between 1 and {MAX_FILES} files."
        )));
    }
    let mut files: Vec<ModelFile> = Vec::with_capacity(draft.files.len());
    for file in &draft.files {
        let path = ModelPath::new(&file.path).ok_or_else(|| {
            ModelsError::Invalid(format!(
                "{} is not a file name the studio can keep. Use plain names without spaces.",
                file.path
            ))
        })?;
        if files.iter().any(|known| known.path == path.as_str()) {
            return Err(ModelsError::Invalid(format!(
                "{} is listed twice.",
                file.path
            )));
        }
        files.push(ModelFile {
            path: path.as_str().to_owned(),
            bytes: file.bytes,
        });
    }
    Ok(files)
}

async fn hub_files(
    desk: &Desk,
    owner: Uuid,
    draft: &NewModel,
) -> Result<(Repository, Revision, Vec<ModelFile>), ModelsError> {
    let repository = draft
        .repository
        .as_deref()
        .map(str::trim)
        .and_then(Repository::new)
        .ok_or_else(|| {
            ModelsError::Invalid(
                "Give the Hugging Face model as owner/name, such as Qwen/Qwen2.5-0.5B-Instruct."
                    .to_owned(),
            )
        })?;
    let revision = Revision::new(
        draft
            .revision
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty()),
    )
    .ok_or_else(|| {
        ModelsError::Invalid(
            "The version must be a branch, tag or commit name such as main.".to_owned(),
        )
    })?;
    let token = within(desk.secrets.read(&token_name(owner))).await?;
    let listed = desk
        .hub
        .listing(
            &repository,
            &revision,
            token.as_ref().map(SecretString::expose),
        )
        .await?;
    let names: Vec<&str> = listed.iter().map(|file| file.path.as_str()).collect();
    let files = listed
        .iter()
        .filter(|file| check::wanted(&file.path, &names) && ModelPath::new(&file.path).is_some())
        .cloned()
        .collect();
    Ok((repository, revision, files))
}

pub(crate) async fn create(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    draft: NewModel,
) -> Result<Uuid, ModelsError> {
    let owner = caller.user().as_uuid();
    let name = domain::plain_text("model a name", &draft.name, MAX_NAME_CHARS, true)
        .map_err(ModelsError::Invalid)?;
    let slug = domain::slug(&name).ok_or_else(|| {
        ModelsError::Invalid(
            "Give the model a name with letters or numbers, such as qwen-tutor.".to_owned(),
        )
    })?;
    let (repository, revision, files, first_state) = match draft.source {
        Source::HuggingFace => {
            let (repository, revision, files) = hub_files(desk, owner, &draft).await?;
            (
                Some(repository.as_str().to_owned()),
                Some(revision.as_str().to_owned()),
                files,
                ModelState::Downloading,
            )
        }
        Source::Upload => (None, None, uploaded_files(&draft)?, ModelState::Uploading),
    };
    if !files.iter().any(|file| file.path == "config.json") {
        return Err(ModelsError::Invalid(
            "The model has no config.json at the top of its files, so it cannot be served. Choose the folder that holds config.json."
                .to_owned(),
        ));
    }
    let total: u64 = files.iter().map(|file| file.bytes).sum();
    let largest = gib_policy(state, &desk.largest);
    if total > largest {
        return Err(ModelsError::TooLarge(format!(
            "The model is {}; a model may be at most {}.",
            check::size_text(total),
            check::size_text(largest)
        )));
    }
    let id = Uuid::now_v7();
    let now = state.clock.now();
    let mut transaction = state.db.pool().begin().await?;
    store::lock_owner(&mut *transaction, owner).await?;
    let space = Space {
        quota: gib_policy(state, &desk.quota),
        used: unsigned(store::used_bytes(&mut *transaction, owner).await?),
    };
    if !space.fits(total) {
        return Err(ModelsError::TooLarge(format!(
            "The model is {} and you have {} left of your model storage. Delete a model you no longer need first.",
            check::size_text(total),
            check::size_text(space.left())
        )));
    }
    let inserted = store::insert_entry(
        &mut transaction,
        &NewEntry {
            id,
            owner,
            name: &name,
            slug: &slug,
            source: draft.source,
            repository: repository.as_deref(),
            revision: revision.as_deref(),
            state: first_state,
            bytes: signed(total),
            at: now,
        },
        &files,
    )
    .await;
    if let Err(error) = inserted {
        return Err(if store::violates(&error, store::ONE_SLUG) {
            ModelsError::Refused(format!(
                "You already have a model called {name}. Choose another name."
            ))
        } else {
            error.into()
        });
    }
    transaction.commit().await?;
    let detail = match &repository {
        Some(repository) => format!("Started downloading {repository} from Hugging Face."),
        None => format!("Started uploading {} files.", files.len()),
    };
    record(state, id, None, Some(owner), "added", &detail).await?;
    if draft.source == Source::HuggingFace {
        download::enqueue(state, id, 0).await?;
    }
    Ok(id)
}

pub(crate) async fn retry(
    state: &PluginState,
    caller: &Caller,
    model: Uuid,
) -> Result<(), ModelsError> {
    let entry = owned(state, caller, model).await?;
    if entry.source != Source::HuggingFace
        || !matches!(entry.state, ModelState::Failed | ModelState::Downloading)
    {
        return Err(ModelsError::Refused(
            "Only a Hugging Face download that stopped can be tried again.".to_owned(),
        ));
    }
    let now = state.clock.now();
    store::set_state(state.db.pool(), model, ModelState::Downloading, None, now).await?;
    record(
        state,
        model,
        None,
        Some(entry.owner_id),
        "retried",
        "Tried the download again.",
    )
    .await?;
    download::enqueue(state, model, now.unix_timestamp()).await
}

pub(crate) async fn delete(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    model: Uuid,
) -> Result<(), ModelsError> {
    let entry = owned(state, caller, model).await?;
    let pool = state.db.pool();
    if store::requests_of_model(pool, model)
        .await?
        .iter()
        .any(|request| request.state.open())
    {
        return Err(ModelsError::Refused(
            "This model has a sharing request or is shared with others. Withdraw the request, or ask an administrator to stop sharing it, first."
                .to_owned(),
        ));
    }
    engine::stop_model(state, desk, model).await?;
    let mut transaction = pool.begin().await?;
    store::forget_closed_requests(&mut *transaction, model).await?;
    store::remove_entry(&mut *transaction, model).await?;
    transaction.commit().await?;
    desk.shelf.remove(entry.owner_id, model).await?;
    record(
        state,
        model,
        None,
        Some(entry.owner_id),
        "deleted",
        &format!("Deleted {}.", entry.name),
    )
    .await
}

pub(crate) async fn save_token(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    token: &str,
) -> Result<(), ModelsError> {
    let token = token.trim();
    if token.is_empty()
        || token.chars().count() > MAX_TOKEN_CHARS
        || token.chars().any(char::is_whitespace)
    {
        return Err(ModelsError::Invalid(
            "Paste the Hugging Face access token, which starts with hf_.".to_owned(),
        ));
    }
    within(desk.secrets.write(
        &token_name(caller.user().as_uuid()),
        &SecretString::new(token),
        studio_auth::user::UserId::from_uuid(caller.user().as_uuid()),
        state.clock.now(),
    ))
    .await
}

pub(crate) async fn forget_token(desk: &Desk, caller: &Caller) -> Result<(), ModelsError> {
    within(desk.secrets.delete(&token_name(caller.user().as_uuid()))).await
}

pub(crate) fn target_of(desk: &Desk, entry: &EntryRow, path: &ModelPath) -> PathBuf {
    desk.shelf.file(entry.owner_id, entry.id, path)
}

pub(crate) async fn receive(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    model: Uuid,
    path: &str,
    offset: u64,
    body: axum::body::Body,
) -> Result<u64, ModelsError> {
    let entry = owned(state, caller, model).await?;
    if entry.state != ModelState::Uploading {
        return Err(ModelsError::Refused(
            "This model is not waiting for files.".to_owned(),
        ));
    }
    let path = ModelPath::new(path).ok_or(ModelsError::NotFound)?;
    let file = store::files_of(state.db.pool(), model)
        .await?
        .into_iter()
        .find(|file| file.path == path.as_str())
        .ok_or_else(|| {
            ModelsError::Invalid(format!(
                "{} was not in the list of files for this model.",
                path.as_str()
            ))
        })?;
    let target = target_of(desk, &entry, &path);
    let appended = desk
        .shelf
        .append(
            &target,
            offset,
            unsigned(file.bytes),
            body.into_data_stream(),
        )
        .await;
    if let Err(Received::WrongOffset { held }) = &appended {
        let held = signed(*held).min(file.bytes);
        store::set_received(state.db.pool(), model, path.as_str(), held).await?;
    }
    let received = appended.map_err(|error| match error {
        Received::WrongOffset { held } => ModelsError::WrongOffset { held },
        Received::TooLarge { .. } => ModelsError::Invalid(format!(
            "{} is larger than the size it was listed with.",
            path.as_str()
        )),
        Received::Interrupted(reason) => ModelsError::Refused(format!(
            "The file stopped arriving part-way ({reason}). Send the rest again."
        )),
        Received::Io(error) => ModelsError::Files(error),
    })?;
    store::set_received(state.db.pool(), model, path.as_str(), signed(received)).await?;
    Ok(received)
}

pub(crate) async fn finish(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    model: Uuid,
) -> Result<(), ModelsError> {
    let entry = owned(state, caller, model).await?;
    if entry.state != ModelState::Uploading {
        return Err(ModelsError::Refused(
            "This model is not waiting for files.".to_owned(),
        ));
    }
    for file in store::files_of(state.db.pool(), model).await? {
        let held = match ModelPath::new(&file.path) {
            Some(path) => desk.shelf.held(&target_of(desk, &entry, &path)).await?,
            None => 0,
        };
        if held != unsigned(file.bytes) {
            return Err(ModelsError::Refused(format!(
                "{} has {} of its {} bytes. Send the rest of it first.",
                file.path, held, file.bytes
            )));
        }
    }
    inspect(state, desk, &entry).await
}

pub(crate) async fn inspect(
    state: &PluginState,
    desk: &Desk,
    entry: &EntryRow,
) -> Result<(), ModelsError> {
    let files: Vec<ModelFile> = store::files_of(state.db.pool(), entry.id)
        .await?
        .into_iter()
        .map(|file| ModelFile {
            path: file.path,
            bytes: unsigned(file.bytes),
        })
        .collect();
    let config = desk.shelf.config(entry.owner_id, entry.id).await?;
    let inspection = check::inspect(&files, config.as_deref(), &limits(state, desk));
    save_inspection(state, entry, &inspection).await
}

async fn save_inspection(
    state: &PluginState,
    entry: &EntryRow,
    inspection: &Inspection,
) -> Result<(), ModelsError> {
    let failed: Vec<&Check> = inspection.checks.iter().filter(|check| !check.ok).collect();
    let problem = failed.first().map(|check| check.detail.clone());
    let model_state = if failed.is_empty() {
        ModelState::Ready
    } else {
        ModelState::Failed
    };
    store::record_inspection(
        state.db.pool(),
        entry.id,
        &store::Inspected {
            state: model_state,
            problem: problem.as_deref(),
            architecture: inspection.architecture.as_deref(),
            gpu_gib: i32::try_from(inspection.gpu_gib).ok(),
            checks: &inspection.checks,
        },
        state.clock.now(),
    )
    .await?;
    let detail = match &problem {
        None => "Checked the files: the model is ready to test.".to_owned(),
        Some(problem) => format!("Checked the files: {problem}"),
    };
    record(state, entry.id, None, None, "checked", &detail).await
}

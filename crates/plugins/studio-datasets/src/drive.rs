use std::collections::VecDeque;
use std::fmt::Write as _;
use std::ops::Deref;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use studio_auth::pkce::PkceVerifier;
use studio_auth::secret::{SecretSource, SecretString};
use studio_auth::user::UserId as AuthUserId;
use studio_plugin::{Caller, IdempotencyKey, Job, PluginState};
use time::Duration;
use uuid::Uuid;

use crate::ONEDRIVE;
use crate::domain::{self, Kind, MAX_NAME_CHARS};
use crate::error::DatasetsError;
use crate::files::{Received, RelativePath};
use crate::onedrive::{DriveError, DriveItem, OneDrive};
use crate::service::{self, Desk, Details, Outcome, Target};
use crate::store::{self, ImportRow};
use crate::view::{DriveItemView, DriveState, ImportDraft, ImportView, OneDriveStatus};

const PENDING_LIFETIME: Duration = Duration::minutes(10);
const MAX_IMPORT_FILES: usize = 2_000;
const MAX_IMPORT_DEPTH: usize = 10;
const NOT_CONNECTED: &str = "Connect OneDrive first, from the Datasets page.";
const RECONNECT: &str = "Microsoft asked you to sign in again. Connect OneDrive again, then retry.";
const NO_SIGN_IN: &str = "OneDrive import needs the studio to use Microsoft sign-in. Ask the studio admin to set up Microsoft Entra sign-in.";
const OFF: &str = "OneDrive import is not turned on for this studio.";
const TURNED_OFF: &str = "Your administrator has turned off OneDrive import.";

#[derive(Serialize, Deserialize)]
pub(crate) struct ImportJob {
    pub(crate) import: Uuid,
}

impl Job for ImportJob {
    const KIND: &'static str = "datasets.import_onedrive";
}

pub(crate) struct Linked {
    pub(crate) client: OneDrive,
    pub(crate) secrets: Arc<dyn SecretSource>,
}

impl Deref for Linked {
    type Target = OneDrive;

    fn deref(&self) -> &OneDrive {
        &self.client
    }
}

pub(crate) enum Callback {
    Connected,
    Refused,
    Expired,
    Failed,
}

impl Callback {
    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::Refused => "refused",
            Self::Expired => "expired",
            Self::Failed => "failed",
        }
    }
}

fn secret_name(owner: Uuid) -> String {
    format!("datasets.onedrive.{owner}")
}

fn allowed(state: &PluginState) -> Outcome<()> {
    if state.policy().flag(&ONEDRIVE) {
        Ok(())
    } else {
        Err(DatasetsError::NotAllowed(TURNED_OFF.to_owned()))
    }
}

fn drive(desk: &Desk) -> Outcome<&Linked> {
    match (&desk.onedrive, &desk.settings.onedrive) {
        (Some(drive), _) => Ok(drive),
        (None, Some(_)) => Err(DatasetsError::OneDriveOff(NO_SIGN_IN.to_owned())),
        (None, None) => Err(DatasetsError::OneDriveOff(OFF.to_owned())),
    }
}

fn drive_failure(error: DriveError) -> DatasetsError {
    match error {
        DriveError::Expired => DatasetsError::OneDriveOff(RECONNECT.to_owned()),
        DriveError::Missing => DatasetsError::Invalid(
            "That file or folder is no longer in your OneDrive. Refresh the list.".to_owned(),
        ),
        DriveError::Upstream(reason) => {
            tracing::warn!(%reason, "OneDrive did not answer as expected");
            DatasetsError::OneDrive(
                "OneDrive did not answer just now. Try again in a minute.".to_owned(),
            )
        }
    }
}

pub(crate) async fn status(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
) -> Outcome<OneDriveStatus> {
    let off = |state| OneDriveStatus {
        state,
        drive_owner: None,
        connected_at: None,
    };
    let switched_on = state.policy().flag(&ONEDRIVE);
    match (&desk.onedrive, &desk.settings.onedrive) {
        (None, Some(_)) if switched_on => return Ok(off(DriveState::NeedsMicrosoftSignIn)),
        (None, _) => return Ok(off(DriveState::Off)),
        (Some(_), _) => {}
    }
    let link = store::link(state.db.pool(), caller.user().as_uuid()).await?;
    Ok(match (link, switched_on) {
        (Some(link), on) => OneDriveStatus {
            state: if on {
                DriveState::Connected
            } else {
                DriveState::Off
            },
            drive_owner: Some(link.drive_owner),
            connected_at: Some(link.connected_at),
        },
        (None, true) => off(DriveState::NotConnected),
        (None, false) => off(DriveState::Off),
    })
}

pub(crate) fn random_state() -> Result<String, getrandom::Error> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes)?;
    Ok(bytes
        .iter()
        .fold(String::with_capacity(64), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        }))
}

pub(crate) async fn connect(state: &PluginState, desk: &Desk, caller: &Caller) -> Outcome<String> {
    allowed(state)?;
    let drive = drive(desk)?;
    let verifier = PkceVerifier::generate()?;
    let key = random_state()?;
    let now = state.clock.now();
    store::forget_pending_before(state.db.pool(), now - PENDING_LIFETIME).await?;
    store::insert_pending(
        state.db.pool(),
        &key,
        caller.user().as_uuid(),
        verifier.as_str(),
        now,
    )
    .await?;
    drive
        .authorize_url(&key, &verifier.challenge())
        .map(String::from)
        .map_err(drive_failure)
}

pub(crate) struct Reply {
    pub(crate) code: Option<String>,
    pub(crate) state: Option<String>,
    pub(crate) error: Option<String>,
}

pub(crate) async fn finish_connect(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    reply: Reply,
) -> Callback {
    match try_finish(state, desk, caller, reply).await {
        Ok(callback) => callback,
        Err(error) => {
            tracing::warn!(%error, "a OneDrive connection could not be finished");
            Callback::Failed
        }
    }
}

async fn try_finish(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    reply: Reply,
) -> Outcome<Callback> {
    let Ok(drive) = drive(desk) else {
        return Ok(Callback::Failed);
    };
    let Some(key) = reply.state.filter(|key| !key.is_empty()) else {
        return Ok(Callback::Expired);
    };
    let owner = caller.user().as_uuid();
    let now = state.clock.now();
    let pending = store::take_pending(state.db.pool(), &key).await?;
    let Some(pending) = pending.filter(|pending| {
        pending.owner_id == owner && pending.created_at + PENDING_LIFETIME >= now
    }) else {
        return Ok(Callback::Expired);
    };
    if reply.error.is_some() {
        return Ok(Callback::Refused);
    }
    let Some(code) = reply.code.filter(|code| !code.is_empty()) else {
        return Ok(Callback::Refused);
    };
    let tokens = match drive.redeem(&code, &pending.verifier).await {
        Ok(tokens) => tokens,
        Err(DriveError::Expired) => return Ok(Callback::Expired),
        Err(error) => {
            tracing::warn!(%error, "Microsoft did not give a OneDrive token");
            return Ok(Callback::Failed);
        }
    };
    let Some(refresh) = tokens.refresh_token else {
        tracing::warn!("Microsoft gave no refresh token; is offline_access granted?");
        return Ok(Callback::Failed);
    };
    let drive_owner = match drive.drive_owner(&tokens.access_token).await {
        Ok(owner) => owner,
        Err(error) => {
            tracing::warn!(%error, "the OneDrive could not be read after connecting");
            return Ok(Callback::Failed);
        }
    };
    drive
        .secrets
        .write(
            &secret_name(owner),
            &SecretString::new(refresh),
            AuthUserId::from_uuid(owner),
            now,
        )
        .await?;
    store::save_link(state.db.pool(), owner, &drive_owner, now).await?;
    Ok(Callback::Connected)
}

pub(crate) async fn disconnect(state: &PluginState, desk: &Desk, caller: &Caller) -> Outcome<()> {
    forget(state, desk, caller.user().as_uuid()).await
}

async fn forget(state: &PluginState, desk: &Desk, owner: Uuid) -> Outcome<()> {
    drive(desk)?.secrets.delete(&secret_name(owner)).await?;
    store::delete_link(state.db.pool(), owner).await?;
    Ok(())
}

async fn access(state: &PluginState, desk: &Desk, owner: Uuid) -> Outcome<String> {
    let drive = drive(desk)?;
    let name = secret_name(owner);
    let Some(refresh) = drive.secrets.read(&name).await? else {
        return Err(DatasetsError::OneDriveOff(NOT_CONNECTED.to_owned()));
    };
    match drive.refresh(refresh.expose()).await {
        Ok(tokens) => {
            if let Some(rotated) = tokens.refresh_token
                && rotated != refresh.expose()
            {
                drive
                    .secrets
                    .write(
                        &name,
                        &SecretString::new(rotated),
                        AuthUserId::from_uuid(owner),
                        state.clock.now(),
                    )
                    .await?;
            }
            Ok(tokens.access_token)
        }
        Err(DriveError::Expired) => {
            forget(state, desk, owner).await?;
            Err(DatasetsError::OneDriveOff(RECONNECT.to_owned()))
        }
        Err(error) => Err(drive_failure(error)),
    }
}

fn item_view(item: DriveItem) -> Option<DriveItemView> {
    let folder = item.folder.as_ref();
    if folder.is_none() && item.file.is_none() {
        return None;
    }
    Some(DriveItemView {
        children: folder.map_or(0, |folder| folder.child_count),
        folder: folder.is_some(),
        bytes: item.size,
        id: item.id,
        name: item.name,
    })
}

pub(crate) async fn items(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    folder: Option<&str>,
) -> Outcome<Vec<DriveItemView>> {
    allowed(state)?;
    let token = access(state, desk, caller.user().as_uuid()).await?;
    let drive = drive(desk)?;
    let mut items: Vec<DriveItemView> = drive
        .children(&token, folder.filter(|folder| !folder.is_empty()))
        .await
        .map_err(drive_failure)?
        .into_iter()
        .filter_map(item_view)
        .collect();
    items.sort_by(|left, right| {
        right
            .folder
            .cmp(&left.folder)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    Ok(items)
}

fn import_view(row: ImportRow) -> ImportView {
    ImportView {
        id: row.id,
        item_name: row.item_name,
        status: row.status,
        message: row.message,
        dataset_id: row.dataset_id,
        created_at: row.created_at,
    }
}

pub(crate) async fn imports(state: &PluginState, caller: &Caller) -> Outcome<Vec<ImportView>> {
    Ok(store::imports_of(state.db.pool(), caller.user().as_uuid())
        .await?
        .into_iter()
        .map(import_view)
        .collect())
}

pub(crate) async fn start_import(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    draft: ImportDraft,
) -> Outcome<ImportView> {
    allowed(state)?;
    let owner = caller.user().as_uuid();
    if draft.item_id.trim().is_empty() {
        return Err(DatasetsError::Invalid(
            "Choose a file or folder to copy.".to_owned(),
        ));
    }
    if let Some(dataset) = draft.dataset_id {
        let entry = store::entry(state.db.pool(), owner, dataset)
            .await?
            .ok_or(DatasetsError::NotFound)?;
        if entry.owner_id != owner {
            return Err(DatasetsError::NotAllowed(
                "Only the person who added this dataset can add a new version.".to_owned(),
            ));
        }
    }
    let token = access(state, desk, owner).await?;
    let item = drive(desk)?
        .item(&token, &draft.item_id)
        .await
        .map_err(drive_failure)?;
    let row = ImportRow {
        id: Uuid::now_v7(),
        owner_id: owner,
        item_id: item.id,
        item_name: item.name,
        dataset_id: draft.dataset_id,
        status: "waiting".to_owned(),
        message: None,
        created_at: state.clock.now(),
    };
    store::insert_import(state.db.pool(), &row).await?;
    state
        .jobs
        .enqueue(
            &ImportJob { import: row.id },
            &IdempotencyKey::new(row.id.to_string())
                .map_err(|error| DatasetsError::Invalid(error.to_string()))?,
        )
        .await?;
    Ok(import_view(row))
}

struct Planned {
    id: String,
    path: String,
    bytes: u64,
}

async fn plan(drive: &OneDrive, token: &str, root: &DriveItem) -> Outcome<Vec<Planned>> {
    if root.folder.is_none() {
        return Ok(vec![Planned {
            id: root.id.clone(),
            path: root.name.clone(),
            bytes: root.size,
        }]);
    }
    let mut planned = Vec::new();
    let mut folders = VecDeque::from([(root.id.clone(), String::new(), 0_usize)]);
    while let Some((id, prefix, depth)) = folders.pop_front() {
        for child in drive
            .children(token, Some(&id))
            .await
            .map_err(drive_failure)?
        {
            if child.name.starts_with('.') {
                continue;
            }
            let path = if prefix.is_empty() {
                child.name.clone()
            } else {
                format!("{prefix}/{}", child.name)
            };
            if child.folder.is_some() {
                if depth + 1 >= MAX_IMPORT_DEPTH {
                    return Err(DatasetsError::Invalid(format!(
                        "The folder has more than {MAX_IMPORT_DEPTH} levels of folders inside it. Choose a folder further down."
                    )));
                }
                folders.push_back((child.id, path, depth + 1));
            } else if child.file.is_some() {
                planned.push(Planned {
                    id: child.id,
                    path,
                    bytes: child.size,
                });
                if planned.len() > MAX_IMPORT_FILES {
                    return Err(DatasetsError::Invalid(format!(
                        "The folder holds more than {MAX_IMPORT_FILES} files. Zip it, or choose a smaller folder."
                    )));
                }
            }
        }
    }
    if planned.is_empty() {
        return Err(DatasetsError::Invalid(
            "The folder has no files to copy.".to_owned(),
        ));
    }
    Ok(planned)
}

pub(crate) async fn run_import(state: &PluginState, desk: &Desk, import: Uuid) -> Outcome<()> {
    let Some(row) = store::import(state.db.pool(), import).await? else {
        return Ok(());
    };
    if matches!(row.status.as_str(), "done" | "failed") {
        return Ok(());
    }
    store::set_import(
        state.db.pool(),
        import,
        "copying",
        None,
        None,
        state.clock.now(),
    )
    .await?;
    let upload = Uuid::now_v7();
    let outcome = copy(state, desk, &row, upload).await;
    let now = state.clock.now();
    match outcome {
        Ok(saved) => {
            let message = format!(
                "Copied {} {} ({}) as version {}.",
                saved.files,
                if saved.files == 1 { "file" } else { "files" },
                domain::size_text(saved.bytes),
                saved.version
            );
            store::set_import(
                state.db.pool(),
                import,
                "done",
                Some(&message),
                Some(saved.id),
                now,
            )
            .await?;
        }
        Err(error) => {
            if let Err(cleanup) = clear_upload(state, desk, upload).await {
                tracing::warn!(%upload, error = %cleanup, "a failed import's files could not be removed");
            }
            if error.problem().status().is_server_error() {
                tracing::warn!(%import, %error, "a OneDrive import failed");
            }
            store::set_import(
                state.db.pool(),
                import,
                "failed",
                Some(&error.for_person()),
                None,
                now,
            )
            .await?;
        }
    }
    Ok(())
}

async fn clear_upload(state: &PluginState, desk: &Desk, upload: Uuid) -> Outcome<()> {
    store::delete_upload(state.db.pool(), upload).await?;
    desk.shelf.discard(upload).await?;
    Ok(())
}

async fn copy(
    state: &PluginState,
    desk: &Desk,
    row: &ImportRow,
    upload: Uuid,
) -> Outcome<service::Saved> {
    let owner = row.owner_id;
    let drive = drive(desk)?;
    let token = access(state, desk, owner).await?;
    let root = drive
        .item(&token, &row.item_id)
        .await
        .map_err(drive_failure)?;
    let planned = plan(drive, &token, &root).await?;
    let base = store::base_gib(state.db.pool(), owner)
        .await?
        .map_or(desk.settings.student_gib, service::count);
    let mut connection = state.db.pool().acquire().await?;
    let space = service::space_of(&mut connection, owner, base).await?;
    drop(connection);
    let max_file = desk.settings.max_file_bytes;
    let total: u64 = planned.iter().map(|file| file.bytes).sum();
    if planned.iter().any(|file| file.bytes > max_file) || total > space.left() {
        return Err(service::too_large(space.left(), max_file));
    }
    store::insert_upload(
        state.db.pool(),
        upload,
        owner,
        "onedrive",
        state.clock.now(),
    )
    .await?;
    desk.shelf.open_staging(upload).await?;
    let mut left = space.left();
    for file in &planned {
        let path = RelativePath::new(&file.path).ok_or_else(|| {
            DatasetsError::Invalid(format!(
                "{} has a name the studio cannot store. Rename it in OneDrive and try again.",
                file.path
            ))
        })?;
        let response = drive
            .download(&token, &file.id)
            .await
            .map_err(drive_failure)?;
        let cap = max_file.min(left);
        let bytes = match desk
            .shelf
            .receive(upload, &path, Box::pin(response.bytes_stream()), cap)
            .await
        {
            Ok(bytes) => bytes,
            Err(Received::TooLarge { .. }) => return Err(service::too_large(left, max_file)),
            Err(Received::Duplicate(name)) => {
                return Err(DatasetsError::Invalid(format!(
                    "Two files are both called {name}. Rename one in OneDrive and try again."
                )));
            }
            Err(Received::Interrupted(reason)) => {
                tracing::warn!(%reason, "a OneDrive download stopped part-way");
                return Err(DatasetsError::OneDrive(
                    "A file stopped downloading part-way. Try the import again.".to_owned(),
                ));
            }
            Err(Received::Io(error)) => return Err(error.into()),
        };
        left = left.saturating_sub(bytes);
        store::grow_upload(state.db.pool(), upload, service::signed(bytes)).await?;
    }
    let details = Details {
        name: import_name(&root.name),
        description: String::new(),
        source: "Copied from OneDrive".to_owned(),
        licence: None,
        kind: Kind::Private,
        personal_data: false,
        batches: Vec::new(),
    };
    let target = match row.dataset_id {
        Some(dataset) => Target::Version(dataset),
        None => Target::New(&details),
    };
    service::save_upload(state, desk, owner, upload, target).await
}

fn import_name(name: &str) -> String {
    let cleaned = domain::clean_text(name);
    let name: String = cleaned.chars().take(MAX_NAME_CHARS).collect();
    if name.is_empty() {
        "OneDrive import".to_owned()
    } else {
        name
    }
}

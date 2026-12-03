mod diff;
pub(crate) mod http;
mod store;
mod view;

use serde::Serialize;
use sha2::{Digest, Sha256};
use studio_plugin::events::NotebookSubmitted;
use studio_plugin::{Caller, PluginState, UserId};
use studio_ports::blobs::{BlobKey, BlobStore};
use studio_ports::notebooks::ServerState;
use uuid::Uuid;

use crate::error::NotebookError;
use crate::hub::hub_name;
use crate::shelf::LabNotebook;
use crate::{Shared, lab_folder, working};

pub(crate) use self::store::Version;

pub(crate) const KEEP: usize = 20;
pub(crate) const MAX_BYTES: usize = 20 * 1024 * 1024;
pub(crate) const BODY_LIMIT: usize = 48 * 1024 * 1024;
const MAX_NOTE_CHARS: usize = 200;
const SUBMITTED_FILE: &str = "submitted.ipynb";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[sqlx(type_name = "notebooks_version_kind", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Manual,
    Submitted,
    SessionEnded,
    BeforeRestore,
}

impl Kind {
    pub(crate) fn automatic(self) -> bool {
        self != Self::Manual
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Owner {
    pub student: UserId,
    pub lab: Uuid,
}

pub(crate) struct Snapshot<'a> {
    pub kind: Kind,
    pub note: &'a str,
    pub file_name: &'a str,
    pub text: String,
}

pub(crate) struct Working {
    pub file_name: String,
    pub text: String,
}

pub(crate) fn to_drop(oldest_first: &[(Uuid, Kind)], newest: Uuid, keep: usize) -> Vec<Uuid> {
    let excess = oldest_first.len().saturating_sub(keep);
    let others = || oldest_first.iter().filter(|(id, _)| *id != newest);
    others()
        .filter(|(_, kind)| kind.automatic())
        .chain(others().filter(|(_, kind)| !kind.automatic()))
        .map(|(id, _)| *id)
        .take(excess)
        .collect()
}

fn digest(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

fn checked(snapshot: &Snapshot<'_>) -> Result<String, NotebookError> {
    if snapshot.note.trim().chars().count() > MAX_NOTE_CHARS {
        return Err(NotebookError::NoteTooLong);
    }
    if snapshot.text.len() > MAX_BYTES {
        return Err(NotebookError::TooLarge);
    }
    view::cells(&snapshot.text)?;
    Ok(digest(&snapshot.text))
}

pub(crate) async fn keep(
    state: &PluginState,
    files: &dyn BlobStore,
    owner: Owner,
    snapshot: Snapshot<'_>,
) -> Result<Version, NotebookError> {
    let digest = checked(&snapshot)?;
    save(state, files, owner, snapshot, digest).await
}

pub(crate) async fn keep_if_changed(
    state: &PluginState,
    files: &dyn BlobStore,
    owner: Owner,
    snapshot: Snapshot<'_>,
) -> Result<Option<Version>, NotebookError> {
    let digest = checked(&snapshot)?;
    if store::latest_digest(state.db.pool(), owner)
        .await?
        .as_deref()
        == Some(digest.as_str())
    {
        return Ok(None);
    }
    save(state, files, owner, snapshot, digest).await.map(Some)
}

async fn save(
    state: &PluginState,
    files: &dyn BlobStore,
    owner: Owner,
    snapshot: Snapshot<'_>,
    digest: String,
) -> Result<Version, NotebookError> {
    let id = Uuid::now_v7();
    let key = BlobKey::new(format!(
        "notebooks/versions/{}/{}/{id}.ipynb",
        owner.student.as_uuid(),
        owner.lab
    ))?;
    let bytes = i32::try_from(snapshot.text.len()).map_err(|_| NotebookError::TooLarge)?;
    files.put(&key, snapshot.text.into_bytes()).await?;
    let new = store::NewVersion {
        id,
        owner,
        kind: snapshot.kind,
        note: snapshot.note.trim(),
        file_name: snapshot.file_name,
        blob_key: key.as_str(),
        bytes,
        digest: &digest,
        at: state.clock.now(),
    };
    match store::insert_and_trim(state.db.pool(), &new, KEEP).await {
        Ok((version, dropped)) => {
            for old in dropped {
                forget(files, &old).await;
            }
            Ok(version)
        }
        Err(error) => {
            forget(files, key.as_str()).await;
            Err(error.into())
        }
    }
}

async fn forget(files: &dyn BlobStore, key: &str) {
    let removed = match BlobKey::new(key) {
        Ok(key) => files.delete(&key).await.map_err(|error| error.to_string()),
        Err(error) => Err(error.to_string()),
    };
    if let Err(error) = removed {
        tracing::warn!(%error, key, "a notebook version file could not be removed");
    }
}

pub(crate) async fn working_copy(
    shared: &Shared,
    caller: &Caller,
    notebook: &LabNotebook,
    sent: Option<String>,
) -> Result<Working, NotebookError> {
    let file_name = shared.notebook_file(notebook).await?;
    let Some(hub) = shared.server_for(notebook) else {
        let text = sent.ok_or(NotebookError::NotRunning)?;
        return Ok(Working { file_name, text });
    };
    let user = hub_name(caller.user())?;
    if hub.state(&user).await? != ServerState::Running {
        return Err(NotebookError::NotRunning);
    }
    let path = format!("{}/{file_name}", lab_folder(notebook));
    let text = working::read(hub, &user, &path)
        .await?
        .ok_or(NotebookError::WorkingFileMissing)?;
    Ok(Working { file_name, text })
}

pub(crate) async fn put_back(
    shared: &Shared,
    caller: &Caller,
    notebook: &LabNotebook,
    file_name: &str,
    text: &str,
) -> Result<bool, NotebookError> {
    let Some(hub) = shared.server_for(notebook) else {
        return Ok(false);
    };
    let user = hub_name(caller.user())?;
    let path = format!("{}/{file_name}", lab_folder(notebook));
    working::write(hub, &user, &path, text).await?;
    Ok(true)
}

pub(crate) async fn keep_at_session_end(
    shared: &Shared,
    state: &PluginState,
    caller: &Caller,
    lab: Uuid,
    notebook: &LabNotebook,
    sent: Option<String>,
) {
    let kept = async {
        let working = working_copy(shared, caller, notebook, sent).await?;
        keep_if_changed(
            state,
            shared.files.as_ref(),
            Owner {
                student: caller.user(),
                lab,
            },
            Snapshot {
                kind: Kind::SessionEnded,
                note: "",
                file_name: &working.file_name,
                text: working.text,
            },
        )
        .await
    };
    match kept.await {
        Ok(_) | Err(NotebookError::NotRunning | NotebookError::WorkingFileMissing) => {}
        Err(error) => {
            tracing::warn!(%error, %lab, "the notebook could not be kept as a version when it stopped");
        }
    }
}

pub(crate) async fn keep_submitted(
    shared: &Shared,
    state: &PluginState,
    submitted: NotebookSubmitted,
) -> Result<(), NotebookError> {
    let bytes = shared
        .files
        .get(&BlobKey::new(submitted.notebook_key)?)
        .await?;
    let text = String::from_utf8(bytes).map_err(|_| NotebookError::NotANotebook)?;
    let file_name = match shared
        .shelf
        .open_lab(submitted.lab, state.clock.now())
        .await?
    {
        Some(notebook) => match shared.notebook_file(&notebook).await {
            Ok(name) => name,
            Err(NotebookError::NoNotebookFile) => SUBMITTED_FILE.to_owned(),
            Err(error) => return Err(error),
        },
        None => SUBMITTED_FILE.to_owned(),
    };
    keep(
        state,
        shared.files.as_ref(),
        Owner {
            student: submitted.student,
            lab: submitted.lab,
        },
        Snapshot {
            kind: Kind::Submitted,
            note: "",
            file_name: &file_name,
            text,
        },
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{Kind, to_drop};

    fn ids(count: u128) -> Vec<Uuid> {
        (1..=count).map(Uuid::from_u128).collect()
    }

    fn all(ids: &[Uuid], kind: Kind) -> Vec<(Uuid, Kind)> {
        ids.iter().map(|&id| (id, kind)).collect()
    }

    #[test]
    fn keeps_twenty_and_drops_the_oldest_automatic_versions_first() {
        let ids = ids(22);
        let mut kept = all(&ids, Kind::Manual);
        for (position, kind) in [
            (3, Kind::SessionEnded),
            (9, Kind::Submitted),
            (15, Kind::BeforeRestore),
        ] {
            if let Some(entry) = kept.get_mut(position) {
                entry.1 = kind;
            }
        }
        assert_eq!(
            to_drop(&kept, Uuid::from_u128(22), 20),
            vec![Uuid::from_u128(4), Uuid::from_u128(10)]
        );
    }

    #[test]
    fn drops_the_oldest_manual_versions_once_no_automatic_one_is_left() {
        let ids = ids(21);
        let mut kept = all(&ids, Kind::Manual);
        if let Some(newest) = kept.last_mut() {
            newest.1 = Kind::Submitted;
        }
        assert_eq!(
            to_drop(&kept, Uuid::from_u128(21), 20),
            vec![Uuid::from_u128(1)]
        );
    }

    #[test]
    fn never_drops_the_version_just_saved_or_anything_under_the_limit() {
        let ids = ids(20);
        let kept = all(&ids, Kind::SessionEnded);
        assert_eq!(to_drop(&kept, Uuid::from_u128(20), 20).len(), 0);
        assert_eq!(to_drop(&kept[..1], Uuid::from_u128(1), 0).len(), 0);
    }
}

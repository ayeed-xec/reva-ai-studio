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

#[derive(Clone, Copy, Debug, sqlx::FromRow)]
pub(crate) struct Saved {
    pub id: Uuid,
    pub kind: Kind,
    pub autosave: bool,
}

impl Version {
    pub(crate) fn automatic(&self) -> bool {
        self.autosave || self.kind != Kind::Manual
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Owner {
    pub student: UserId,
    pub lab: Uuid,
}

pub(crate) struct Snapshot<'a> {
    pub kind: Kind,
    pub autosave: bool,
    pub note: &'a str,
    pub file_name: &'a str,
    pub text: String,
}

pub(crate) struct Working {
    pub file_name: String,
    pub text: String,
}

pub(crate) fn to_drop(oldest_first: &[Saved], newest: Uuid, keep: usize) -> Vec<Uuid> {
    let excess = oldest_first.len().saturating_sub(keep);
    let handed_in = oldest_first
        .iter()
        .rfind(|saved| saved.kind == Kind::Submitted)
        .map(|saved| saved.id);
    let rank = |saved: &Saved| match saved.kind {
        Kind::SessionEnded | Kind::BeforeRestore => 0,
        Kind::Manual if saved.autosave => 0,
        Kind::Submitted => 1,
        Kind::Manual => 2,
    };
    let mut droppable: Vec<&Saved> = oldest_first
        .iter()
        .filter(|saved| saved.id != newest && Some(saved.id) != handed_in)
        .collect();
    droppable.sort_by_key(|saved| rank(saved));
    droppable
        .into_iter()
        .map(|saved| saved.id)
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
    if store::newest_if_same(state.db.pool(), owner, &digest)
        .await?
        .is_some()
    {
        return Ok(None);
    }
    save(state, files, owner, snapshot, digest).await.map(Some)
}

pub(crate) async fn keep_while_working(
    state: &PluginState,
    files: &dyn BlobStore,
    owner: Owner,
    snapshot: Snapshot<'_>,
) -> Result<(Version, bool), NotebookError> {
    let digest = checked(&snapshot)?;
    let pool = state.db.pool();
    let note = snapshot.note.trim();
    if let Some(newest) = store::newest_if_same(pool, owner, &digest).await? {
        if snapshot.autosave || (!newest.autosave && (note.is_empty() || note == newest.note)) {
            return Ok((newest, false));
        }
        if newest.autosave
            && let Some(version) = store::keep_by_hand(pool, newest.id, note).await?
        {
            return Ok((version, false));
        }
    }
    save(state, files, owner, snapshot, digest)
        .await
        .map(|version| (version, true))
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
        autosave: snapshot.autosave,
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
                autosave: false,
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
            autosave: false,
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

    use super::{Kind, Saved, to_drop};

    fn saved(count: u128) -> Vec<Saved> {
        (1..=count)
            .map(|id| Saved {
                id: Uuid::from_u128(id),
                kind: Kind::Manual,
                autosave: false,
            })
            .collect()
    }

    fn dropped(versions: &[Saved], keep: usize) -> Vec<u128> {
        versions
            .last()
            .map(|newest| to_drop(versions, newest.id, keep))
            .unwrap_or_default()
            .iter()
            .map(Uuid::as_u128)
            .collect()
    }

    #[test]
    fn drops_automatic_versions_first_then_older_hand_ins_then_the_students_own() {
        let mut kept = saved(8);
        kept[1].kind = Kind::Submitted;
        kept[2].autosave = true;
        kept[3].kind = Kind::SessionEnded;
        kept[4].kind = Kind::Submitted;
        kept[5].kind = Kind::BeforeRestore;

        assert_eq!(dropped(&kept, 5), [3, 4, 6]);
        assert_eq!(dropped(&kept, 4), [3, 4, 6, 2]);
        assert_eq!(dropped(&kept, 2), [3, 4, 6, 2, 1, 7]);
    }

    #[test]
    fn never_drops_the_latest_hand_in() {
        let mut kept = saved(30);
        kept[0].kind = Kind::Submitted;

        assert!(!dropped(&kept, 1).contains(&1));
    }

    #[test]
    fn never_drops_the_version_just_saved_or_anything_under_the_limit() {
        let kept = saved(20);

        assert_eq!(dropped(&kept, 20).len(), 0);
        assert_eq!(dropped(&kept[..1], 0).len(), 0);
    }
}

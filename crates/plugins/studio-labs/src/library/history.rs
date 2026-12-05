use std::collections::{BTreeMap, HashMap};

use serde::Serialize;
use studio_auth::service as accounts;
use studio_plugin::{Caller, PluginState};
use studio_ports::blobs::BlobStore;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::LabError;
use crate::library::bundle;
use crate::library::manifest::{LibraryManifest, Status};
use crate::library::notebook::{self, CellKind};
use crate::library::service::{
    Change, LibraryError, fields, library_key, store_files, stored_version, version_number,
    visible_version,
};
use crate::library::store::{self, ChangeKind, HistoryRow, NewVersion, VersionRow};
use crate::{BROWSE_LIBRARY, EDIT_LIBRARY};

const DIFF_CELLS: usize = 4_000_000;
const CONTEXT: usize = 2;

pub struct Edit {
    pub base_version: u32,
    pub manifest: LibraryManifest,
    pub starter: Option<String>,
    pub solution: Option<String>,
    pub checks: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    Same,
    Added,
    Removed,
    Skipped,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Line {
    pub kind: LineKind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileChange {
    Added,
    Removed,
    Changed,
}

pub struct FileEntry {
    pub name: &'static str,
    pub change: FileChange,
    pub diff: Option<Vec<Line>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Upload,
    Edit,
    Restore,
    Hidden,
    Shown,
    Trial,
}

#[derive(Clone)]
pub struct Person {
    pub name: String,
    pub roles: Vec<String>,
}

pub struct Event {
    pub kind: EventKind,
    pub version: Option<u32>,
    pub restored_from: Option<u32>,
    pub file_name: Option<String>,
    pub by: Option<Person>,
    pub at: OffsetDateTime,
    pub changes: Vec<Change>,
    pub files: Vec<FileEntry>,
}

pub fn may_edit(caller: &Caller) -> bool {
    caller.holds(EDIT_LIBRARY) && caller.holds(BROWSE_LIBRARY)
}

async fn files_of(
    blobs: &dyn BlobStore,
    row: &VersionRow,
) -> Result<BTreeMap<String, Vec<u8>>, LibraryError> {
    let mut files = BTreeMap::new();
    for (name, present) in [
        (bundle::STARTER, row.starter_sha256.is_some()),
        (bundle::SOLUTION, row.solution_sha256.is_some()),
        (bundle::CHECKS, row.checks_sha256.is_some()),
    ] {
        if present {
            let bytes = blobs
                .get(&library_key(&row.library_id, row.version, name)?)
                .await?;
            files.insert(name.to_owned(), bytes);
        }
    }
    Ok(files)
}

struct Saving<'a> {
    id: &'a str,
    manifest: LibraryManifest,
    files: BTreeMap<String, Vec<u8>>,
    change: ChangeKind,
    restored_from: Option<i32>,
}

fn same_as(latest: &VersionRow, lab: &bundle::BundleLab) -> bool {
    let mut manifest = latest.manifest.0.clone();
    manifest.version = lab.manifest.version;
    manifest == lab.manifest
        && latest.starter_sha256 == lab.starter.as_deref().map(bundle::sha256)
        && latest.solution_sha256 == lab.solution.as_deref().map(bundle::sha256)
        && latest.checks_sha256 == lab.checks.as_deref().map(bundle::sha256)
}

async fn save(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    base_version: Option<u32>,
    saving: Saving<'_>,
) -> Result<u32, LibraryError> {
    let mut tx = state.db.pool().begin().await?;
    store::serialize_uploads(&mut tx).await?;
    let latest = store::version_numbers(&mut *tx, saving.id)
        .await?
        .last()
        .copied()
        .ok_or(LibraryError::NotFound)?;
    if let Some(base) = base_version
        && stored_version(base)? != latest
    {
        return Err(LibraryError::Moved(version_number(latest)?));
    }
    let latest_row = store::find_version(&mut *tx, saving.id, latest)
        .await?
        .ok_or(LibraryError::NotFound)?;
    let next = latest + 1;
    let mut manifest = saving.manifest;
    manifest.id = saving.id.to_owned();
    manifest.version = version_number(next)?;
    let mut files = saving.files;
    if manifest.status == Status::Planned {
        files.clear();
    }
    files.insert(
        bundle::MANIFEST.to_owned(),
        serde_json::to_vec_pretty(&manifest).map_err(|_| LabError::StoredValue("manifest"))?,
    );
    let mut problems = Vec::new();
    let lab = bundle::read_lab(saving.id, files, &mut problems)
        .ok_or(LibraryError::EditRefused(problems))?;
    if same_as(&latest_row, &lab) {
        return Err(LibraryError::NothingChanged);
    }
    let content = lab
        .content_sha256()
        .map_err(|_| LabError::StoredValue("manifest"))?;
    let at = state.clock.now();
    store_files(blobs, &lab, next).await?;
    store::insert_lab(&mut *tx, saving.id, at).await?;
    store::insert_version(
        &mut *tx,
        &NewVersion {
            library_id: saving.id,
            version: next,
            status: lab.manifest.status,
            manifest: &lab.manifest,
            starter_sha256: lab.starter.as_deref().map(bundle::sha256),
            solution_sha256: lab.solution.as_deref().map(bundle::sha256),
            checks_sha256: lab.checks.as_deref().map(bundle::sha256),
            content_sha256: content,
            change: saving.change,
            created_by: caller.user(),
            upload: None,
            restored_from: saving.restored_from,
            at,
        },
    )
    .await?;
    tx.commit().await?;
    version_number(next)
}

pub async fn edit(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    id: &str,
    edit: Edit,
) -> Result<u32, LibraryError> {
    if !may_edit(caller) {
        return Err(LibraryError::CannotEdit);
    }
    let base = visible_version(state, caller, id, edit.base_version).await?;
    let mut files = files_of(blobs, &base).await?;
    for (name, text) in [
        (bundle::STARTER, edit.starter),
        (bundle::SOLUTION, edit.solution),
        (bundle::CHECKS, edit.checks),
    ] {
        if let Some(text) = text {
            files.insert(name.to_owned(), text.into_bytes());
        }
    }
    save(
        state,
        blobs,
        caller,
        Some(edit.base_version),
        Saving {
            id,
            manifest: edit.manifest,
            files,
            change: ChangeKind::Edit,
            restored_from: None,
        },
    )
    .await
}

pub async fn restore(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    id: &str,
    version: u32,
) -> Result<u32, LibraryError> {
    if !may_edit(caller) {
        return Err(LibraryError::CannotEdit);
    }
    let old = visible_version(state, caller, id, version).await?;
    let files = files_of(blobs, &old).await?;
    save(
        state,
        blobs,
        caller,
        None,
        Saving {
            id,
            manifest: old.manifest.0.clone(),
            files,
            change: ChangeKind::Restore,
            restored_from: Some(old.version),
        },
    )
    .await
}

fn starter_text(bytes: &[u8]) -> Result<String, LibraryError> {
    let notebook = notebook::read(bytes).map_err(|_| LabError::StoredValue("starter"))?;
    Ok(notebook
        .cells
        .iter()
        .enumerate()
        .map(|(index, cell)| {
            let kind = match cell.kind {
                CellKind::Markdown => "markdown",
                CellKind::Code => "code",
                CellKind::Raw => "raw",
            };
            format!("--- cell {} ({kind}) ---\n{}", index + 1, cell.source)
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

fn fold(lines: Vec<Line>) -> Vec<Line> {
    let near: Vec<bool> = (0..lines.len())
        .map(|index| {
            lines[index.saturating_sub(CONTEXT)..(index + CONTEXT + 1).min(lines.len())]
                .iter()
                .any(|line| line.kind != LineKind::Same)
        })
        .collect();
    let mut folded = Vec::new();
    let mut skipped = 0_usize;
    for (line, near) in lines.into_iter().zip(near) {
        if near {
            if skipped > 0 {
                folded.push(Line {
                    kind: LineKind::Skipped,
                    text: skipped.to_string(),
                });
                skipped = 0;
            }
            folded.push(line);
        } else {
            skipped += 1;
        }
    }
    if skipped > 0 {
        folded.push(Line {
            kind: LineKind::Skipped,
            text: skipped.to_string(),
        });
    }
    folded
}

pub fn diff(before: &str, after: &str) -> Option<Vec<Line>> {
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    let width = new.len() + 1;
    if (old.len() + 1).saturating_mul(width) > DIFF_CELLS {
        return None;
    }
    let mut common = vec![0_u32; (old.len() + 1) * width];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            common[i * width + j] = if old[i] == new[j] {
                common[(i + 1) * width + j + 1] + 1
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let mut lines = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < old.len() || j < new.len() {
        let (kind, text) = if i < old.len() && j < new.len() && old[i] == new[j] {
            i += 1;
            j += 1;
            (LineKind::Same, new[j - 1])
        } else if i < old.len()
            && (j == new.len() || common[(i + 1) * width + j] >= common[i * width + j + 1])
        {
            i += 1;
            (LineKind::Removed, old[i - 1])
        } else {
            j += 1;
            (LineKind::Added, new[j - 1])
        };
        lines.push(Line {
            kind,
            text: text.to_owned(),
        });
    }
    Some(fold(lines))
}

async fn starter_of(
    blobs: &dyn BlobStore,
    id: &str,
    row: &HistoryRow,
) -> Result<String, LibraryError> {
    let bytes = blobs
        .get(&library_key(id, row.version, bundle::STARTER)?)
        .await?;
    starter_text(&bytes)
}

async fn file_changes(
    blobs: &dyn BlobStore,
    id: &str,
    before: Option<&HistoryRow>,
    after: &HistoryRow,
) -> Result<Vec<FileEntry>, LibraryError> {
    let mut entries = Vec::new();
    for (name, old, new) in [
        (
            bundle::STARTER,
            before.and_then(|row| row.starter_sha256.as_ref()),
            after.starter_sha256.as_ref(),
        ),
        (
            bundle::SOLUTION,
            before.and_then(|row| row.solution_sha256.as_ref()),
            after.solution_sha256.as_ref(),
        ),
        (
            bundle::CHECKS,
            before.and_then(|row| row.checks_sha256.as_ref()),
            after.checks_sha256.as_ref(),
        ),
    ] {
        let change = match (old, new) {
            (None, Some(_)) => FileChange::Added,
            (Some(_), None) => FileChange::Removed,
            (Some(old), Some(new)) if old != new => FileChange::Changed,
            _ => continue,
        };
        let diff = match (name, before) {
            (bundle::STARTER, Some(before)) if change == FileChange::Changed => diff(
                &starter_of(blobs, id, before).await?,
                &starter_of(blobs, id, after).await?,
            ),
            _ => None,
        };
        entries.push(FileEntry { name, change, diff });
    }
    Ok(entries)
}

fn manifest_changes(before: Option<&LibraryManifest>, after: &LibraryManifest) -> Vec<Change> {
    let empty = vec![String::new(); fields(after).len()];
    let old = before.map_or(empty, |before| {
        fields(before).into_iter().map(|(_, value)| value).collect()
    });
    fields(after)
        .into_iter()
        .zip(old)
        .filter(|((_, after), before)| before != after)
        .map(|((field, after), before)| Change {
            field,
            before,
            after,
        })
        .collect()
}

pub(crate) async fn people(state: &PluginState) -> Result<HashMap<Uuid, Person>, LibraryError> {
    Ok(accounts::users(state.db.pool())
        .await
        .map_err(LabError::from)?
        .into_iter()
        .map(|user| {
            (
                user.id.as_uuid(),
                Person {
                    name: user.display_name,
                    roles: user.roles.into_iter().map(|role| role.name).collect(),
                },
            )
        })
        .collect())
}

pub async fn history(
    state: &PluginState,
    blobs: &dyn BlobStore,
    caller: &Caller,
    id: &str,
) -> Result<Vec<Event>, LibraryError> {
    let rows = store::history(state.db.pool(), id).await?;
    let newest = rows.last().ok_or(LibraryError::NotFound)?;
    visible_version(state, caller, id, version_number(newest.version)?).await?;
    let people = people(state).await?;
    let mut events = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let before = index.checked_sub(1).and_then(|index| rows.get(index));
        events.push(Event {
            kind: match row.change {
                ChangeKind::Upload => EventKind::Upload,
                ChangeKind::Edit => EventKind::Edit,
                ChangeKind::Restore => EventKind::Restore,
            },
            version: Some(version_number(row.version)?),
            restored_from: row.restored_from.map(version_number).transpose()?,
            file_name: row.file_name.clone(),
            by: people.get(&row.created_by).cloned(),
            at: row.created_at,
            changes: manifest_changes(before.map(|row| &row.manifest.0), &row.manifest.0),
            files: file_changes(blobs, id, before, row).await?,
        });
    }
    for row in store::visibility(state.db.pool(), id).await? {
        events.push(Event {
            kind: if row.hidden {
                EventKind::Hidden
            } else {
                EventKind::Shown
            },
            version: None,
            restored_from: None,
            file_name: None,
            by: people.get(&row.changed_by).cloned(),
            at: row.created_at,
            changes: Vec::new(),
            files: Vec::new(),
        });
    }
    for row in store::trials_of_library(state.db.pool(), id).await? {
        events.push(Event {
            kind: EventKind::Trial,
            version: row.library_version.map(version_number).transpose()?,
            restored_from: None,
            file_name: None,
            by: people.get(&row.run_by).cloned(),
            at: row.started_at,
            changes: Vec::new(),
            files: Vec::new(),
        });
    }
    events.sort_by_key(|event| event.at);
    events.reverse();
    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::{LineKind, diff};

    fn kinds(before: &str, after: &str) -> Vec<(LineKind, String)> {
        diff(before, after)
            .unwrap_or_default()
            .into_iter()
            .map(|line| (line.kind, line.text))
            .collect()
    }

    #[test]
    fn a_changed_line_shows_as_removed_and_added_with_far_lines_folded() {
        let before = "a\nb\nc\nd\ne\nf\ng";
        let after = "a\nb\nc\nd\ne\nF\ng";

        assert_eq!(
            kinds(before, after),
            [
                (LineKind::Skipped, "3".to_owned()),
                (LineKind::Same, "d".to_owned()),
                (LineKind::Same, "e".to_owned()),
                (LineKind::Removed, "f".to_owned()),
                (LineKind::Added, "F".to_owned()),
                (LineKind::Same, "g".to_owned()),
            ]
        );
    }

    #[test]
    fn added_lines_at_the_end_and_unchanged_text() {
        assert_eq!(
            kinds("x", "x\ny"),
            [
                (LineKind::Same, "x".to_owned()),
                (LineKind::Added, "y".to_owned())
            ]
        );
        assert_eq!(kinds("x\ny", "x\ny"), [(LineKind::Skipped, "2".to_owned())]);
    }
}

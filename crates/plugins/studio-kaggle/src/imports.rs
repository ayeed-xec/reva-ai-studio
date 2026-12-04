use std::path::{Path, PathBuf};

use futures::StreamExt;
use reqwest::header::CONTENT_DISPOSITION;
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, IdempotencyKey, Job, PluginState};
use tokio::fs::File;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::IMPORT;
use crate::account::{self, Connection, Desk, Outcome, signed, size_text, unsigned};
use crate::api::DatasetSummary;
use crate::error::KaggleError;
use crate::ports::{Kept, NewDataset, Opened};
use crate::store::{self, ImportRow, NewImport};
use crate::unzip::{self, Limits};
use crate::view::{DatasetResult, ImportDraft, ImportView, SearchList, SearchQuery};

const TURNED_OFF: &str = "Your administrator has turned off Kaggle import.";
const ARCHIVE: &str = ".kaggle-download";
const MAX_PART_CHARS: usize = 100;
const MAX_SEARCH_CHARS: usize = 100;
const MAX_PAGE: u32 = 50;
const MAX_FILES: usize = 20_000;
const PROGRESS_EVERY: u64 = 8 * 1_024 * 1_024;

#[derive(Serialize, Deserialize)]
pub(crate) struct ImportJob {
    pub(crate) import: Uuid,
}

impl Job for ImportJob {
    const KIND: &'static str = "kaggle.import_dataset";
}

pub(crate) fn allowed(state: &PluginState) -> Outcome<()> {
    if state.policy().flag(&IMPORT) {
        Ok(())
    } else {
        Err(KaggleError::NotAllowed(TURNED_OFF.to_owned()))
    }
}

fn plain_part(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= MAX_PART_CHARS
        && part.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
        })
        && !part.starts_with('.')
}

pub(crate) fn reference(text: &str) -> Outcome<(String, String)> {
    let text = text.trim();
    let path = text
        .split_once("kaggle.com/datasets/")
        .map_or(text, |(_, rest)| rest);
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    match (parts.next(), parts.next()) {
        (Some(owner), Some(slug)) if plain_part(owner) && plain_part(slug) => {
            Ok((owner.to_owned(), slug.to_owned()))
        }
        _ => Err(KaggleError::Invalid(
            "Give the dataset as owner/name, such as uciml/iris, or paste its kaggle.com address."
                .to_owned(),
        )),
    }
}

fn dataset_url(desk: &Desk, reference: &str) -> String {
    desk.settings
        .site
        .join(&format!("datasets/{reference}"))
        .map_or_else(
            |_| format!("https://www.kaggle.com/datasets/{reference}"),
            String::from,
        )
}

pub(crate) async fn search(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    query: SearchQuery,
) -> Outcome<SearchList> {
    allowed(state)?;
    let owner = caller.user().as_uuid();
    let words: String = query.search.trim().chars().take(MAX_SEARCH_CHARS).collect();
    let page = query.page.unwrap_or(1).clamp(1, MAX_PAGE);
    let connection = account::connection(state, desk, owner).await?;
    let room = desk.shelf.room(owner).await?;
    let found = desk
        .kaggle
        .search(&connection.credentials(), &words, page)
        .await?;
    Ok(SearchList {
        datasets: found
            .into_iter()
            .filter(|dataset| reference(&dataset.reference).is_ok())
            .map(|dataset| DatasetResult {
                url: dataset_url(desk, &dataset.reference),
                fits: dataset
                    .total_bytes
                    .is_none_or(|bytes| bytes <= room.left_bytes),
                reference: dataset.reference,
                title: dataset.title,
                subtitle: dataset.subtitle.filter(|text| !text.trim().is_empty()),
                bytes: dataset.total_bytes,
                licence: licence(dataset.license_name.as_deref()),
                updated: dataset.last_updated,
                downloads: dataset.download_count,
            })
            .collect(),
        left_bytes: room.left_bytes,
    })
}

fn licence(name: Option<&str>) -> Option<String> {
    name.map(str::trim)
        .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("unknown"))
        .map(ToOwned::to_owned)
}

fn import_view(desk: &Desk, row: ImportRow) -> ImportView {
    ImportView {
        url: dataset_url(desk, &row.reference),
        notebook_path: row
            .dataset_slug
            .as_ref()
            .map(|slug| format!("~/datasets/{slug}/")),
        id: row.id,
        reference: row.reference,
        title: row.title,
        licence: row.licence,
        bytes: unsigned(row.bytes),
        received_bytes: unsigned(row.received_bytes),
        status: row.status,
        message: row.message,
        dataset_id: row.dataset_id,
        created_at: row.created_at,
    }
}

pub(crate) async fn imports(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
) -> Outcome<Vec<ImportView>> {
    Ok(store::imports_of(state.db.pool(), caller.user().as_uuid())
        .await?
        .into_iter()
        .map(|row| import_view(desk, row))
        .collect())
}

pub(crate) async fn start(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    draft: ImportDraft,
) -> Outcome<ImportView> {
    allowed(state)?;
    let owner = caller.user().as_uuid();
    let (dataset_owner, slug) = reference(&draft.reference)?;
    let connection = account::connection(state, desk, owner).await?;
    let summary: DatasetSummary = desk
        .kaggle
        .view(&connection.credentials(), &dataset_owner, &slug)
        .await
        .map_err(|failure| match failure {
            crate::api::Failure::Missing => KaggleError::NotFound(
                "Kaggle has no dataset with that name, or it is private to someone else."
                    .to_owned(),
            ),
            other => other.into(),
        })?;
    let room = desk.shelf.room(owner).await?;
    let bytes = summary.total_bytes.unwrap_or(0);
    if bytes > room.left_bytes {
        return Err(KaggleError::TooLarge(format!(
            "This dataset is {}, but you have {} of dataset storage left. Delete a dataset you no longer need, or ask for more storage on the Datasets page.",
            size_text(bytes),
            size_text(room.left_bytes)
        )));
    }
    let reference = format!("{dataset_owner}/{slug}");
    let title = if summary.title.trim().is_empty() {
        slug.clone()
    } else {
        summary.title.trim().to_owned()
    };
    let licence = licence(summary.license_name.as_deref());
    let id = Uuid::now_v7();
    store::insert_import(
        state.db.pool(),
        &NewImport {
            id,
            owner,
            reference: &reference,
            title: &title,
            licence: licence.as_deref(),
            bytes: signed(bytes),
            in_notebook: draft.add_to_notebook,
            at: state.clock.now(),
        },
    )
    .await?;
    state
        .jobs
        .enqueue(
            &ImportJob { import: id },
            &IdempotencyKey::new(id.to_string())
                .map_err(|error| KaggleError::Invalid(error.to_string()))?,
        )
        .await?;
    let row = store::import(state.db.pool(), id)
        .await?
        .ok_or_else(|| KaggleError::NotFound("The import was not saved.".to_owned()))?;
    Ok(import_view(desk, row))
}

pub(crate) async fn run_import(state: &PluginState, desk: &Desk, import: Uuid) -> Outcome<()> {
    let Some(row) = store::import(state.db.pool(), import).await? else {
        return Ok(());
    };
    if matches!(row.status.as_str(), "done" | "failed") {
        return Ok(());
    }
    match fetch(state, desk, &row).await {
        Ok(kept) => {
            let found = if row.in_notebook {
                format!(
                    " Your notebook finds it at ~/datasets/{}/ the next time it starts.",
                    kept.slug
                )
            } else {
                String::new()
            };
            let message = format!(
                "Imported {} {} ({}).{found}",
                kept.files,
                if kept.files == 1 { "file" } else { "files" },
                size_text(kept.bytes)
            );
            store::finish_import(
                state.db.pool(),
                import,
                kept.id,
                &kept.slug,
                &message,
                state.clock.now(),
            )
            .await?;
        }
        Err(error) => {
            if error.problem().status().is_server_error() {
                tracing::warn!(%import, %error, "a Kaggle import failed");
            }
            store::fail_import(
                state.db.pool(),
                import,
                &error.for_person(),
                state.clock.now(),
            )
            .await?;
        }
    }
    Ok(())
}

async fn fetch(state: &PluginState, desk: &Desk, row: &ImportRow) -> Outcome<Kept> {
    let connection = account::connection(state, desk, row.owner_id).await?;
    let opened = desk.shelf.open(row.owner_id).await?;
    let filled = fill(state, desk, row, &connection, &opened).await;
    if filled.is_err()
        && let Err(error) = desk.shelf.discard(opened.id).await
    {
        tracing::warn!(upload = %opened.id, %error, "a failed Kaggle import's files could not be removed");
    }
    filled
}

fn download_name(disposition: Option<&str>, slug: &str) -> String {
    disposition
        .and_then(|value| {
            value
                .split(';')
                .find_map(|part| part.trim().strip_prefix("filename="))
        })
        .map(|name| name.trim_matches('"').trim().to_owned())
        .filter(|name| !name.contains('/') && unzip::safe_path(name))
        .unwrap_or_else(|| slug.to_owned())
}

async fn fill(
    state: &PluginState,
    desk: &Desk,
    row: &ImportRow,
    connection: &Connection,
    opened: &Opened,
) -> Outcome<Kept> {
    let pool = state.db.pool();
    store::set_import(pool, row.id, "downloading", None, state.clock.now()).await?;
    let (owner, slug) = reference(&row.reference)?;
    let response = desk
        .kaggle
        .download(&connection.credentials(), &owner, &slug)
        .await?;
    let name = download_name(
        response
            .headers()
            .get(CONTENT_DISPOSITION)
            .and_then(|value| value.to_str().ok()),
        &slug,
    );
    let archive = opened.folder.join(ARCHIVE);
    let cap = opened.room.left_bytes;
    let mut file = File::create(&archive).await?;
    let mut stream = response.bytes_stream();
    let mut received: u64 = 0;
    let mut reported: u64 = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| {
            tracing::warn!(error = %error.without_url(), "a Kaggle download stopped part-way");
            KaggleError::Unreachable(
                "The download from Kaggle stopped part-way. Import the dataset again.".to_owned(),
            )
        })?;
        received = received.saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX));
        if received > cap {
            return Err(KaggleError::TooLarge(format!(
                "This dataset is larger than the {} of dataset storage you have left. Delete a dataset you no longer need, or ask for more storage.",
                size_text(cap)
            )));
        }
        file.write_all(&chunk).await?;
        if received - reported >= PROGRESS_EVERY {
            reported = received;
            store::received(pool, row.id, signed(received), state.clock.now()).await?;
        }
    }
    file.flush().await?;
    file.sync_all().await?;
    drop(file);
    store::received(pool, row.id, signed(received), state.clock.now()).await?;
    store::set_import(pool, row.id, "unpacking", None, state.clock.now()).await?;
    let limits = Limits {
        total_bytes: opened.room.left_bytes,
        file_bytes: opened.room.max_file_bytes,
        entries: MAX_FILES,
    };
    let folder = opened.folder.clone();
    tokio::task::spawn_blocking(move || settle(&archive, &folder, &name, &limits))
        .await
        .map_err(|error| KaggleError::Io(std::io::Error::other(error)))??;
    let url = dataset_url(desk, &row.reference);
    let kept = desk
        .shelf
        .keep(
            row.owner_id,
            opened.id,
            NewDataset {
                name: row.title.clone(),
                description: format!(
                    "Imported from Kaggle ({url}). Check its licence on Kaggle before sharing it."
                ),
                source: url,
                licence: row.licence.clone(),
                in_notebook: row.in_notebook,
            },
        )
        .await?;
    Ok(kept)
}

fn settle(archive: &Path, folder: &Path, name: &str, limits: &Limits) -> Outcome<()> {
    if unzip::is_zip(archive)? {
        unzip::unpack(archive, folder, limits)?;
        std::fs::remove_file(archive)?;
    } else {
        let size = std::fs::metadata(archive)?.len();
        if size > limits.file_bytes {
            return Err(KaggleError::TooLarge(format!(
                "{name} is larger than the biggest single file the dataset library keeps."
            )));
        }
        let target: PathBuf = folder.join(name);
        std::fs::rename(archive, target)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{download_name, reference};

    #[test]
    fn a_dataset_can_be_named_or_pasted_as_an_address() {
        assert!(matches!(
            reference("uciml/iris"),
            Ok((owner, slug)) if owner == "uciml" && slug == "iris"
        ));
        assert!(matches!(
            reference("https://www.kaggle.com/datasets/uciml/iris?select=Iris.csv"),
            Ok((owner, slug)) if owner == "uciml" && slug == "iris"
        ));
        assert!(reference("iris").is_err());
        assert!(reference("../etc/passwd").is_err());
        assert!(reference("a b/c").is_err());
    }

    #[test]
    fn a_single_file_download_keeps_its_own_name() {
        assert_eq!(
            download_name(Some("attachment; filename=\"Iris.csv\""), "iris"),
            "Iris.csv"
        );
        assert_eq!(
            download_name(Some("attachment; filename=../x"), "iris"),
            "iris"
        );
        assert_eq!(download_name(None, "iris"), "iris");
    }
}

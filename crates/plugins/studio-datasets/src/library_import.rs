use std::io::{Cursor, Read};
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use reqwest::header::CONTENT_TYPE;
use studio_ports::datasets::{DatasetImports, DeclaredDataset, ImportFailed, Imported};
use studio_ports::roster::PersonId;
use uuid::Uuid;
use zip::ZipArchive;

use crate::domain::{
    Kind, MAX_DESCRIPTION_CHARS, MAX_LICENCE_CHARS, MAX_NAME_CHARS, MAX_SOURCE_CHARS,
};
use crate::files::RelativePath;
use crate::intake::{Intake, IntakeError, Room, shortened};
use crate::service::{self, Details, Target};
use crate::store;
use crate::syncing;

const ORIGIN: &str = "library";
const FETCH_TIMEOUT: Duration = Duration::from_secs(600);
const MAX_ENTRIES: usize = 20_000;
const ZIP_MAGIC: &[u8] = b"PK\x03\x04";

pub(crate) struct Unpacked {
    pub(crate) path: RelativePath,
    pub(crate) content: Vec<u8>,
}

fn failed(message: impl Into<String>) -> ImportFailed {
    ImportFailed(message.into())
}

impl From<IntakeError> for ImportFailed {
    fn from(error: IntakeError) -> Self {
        Self(error.to_string())
    }
}

impl Intake {
    fn address(&self, dataset: &DeclaredDataset) -> String {
        self.settings.library_source.as_ref().map_or_else(
            || dataset.source_url.trim().to_owned(),
            |template| template.replace("{slug}", &dataset.slug.to_string()),
        )
    }

    async fn download(&self, address: &str, limit: u64) -> Result<Vec<u8>, ImportFailed> {
        let response = self
            .http
            .get(address)
            .timeout(FETCH_TIMEOUT)
            .send()
            .await
            .map_err(|error| {
                failed(format!(
                    "{address} could not be reached ({})",
                    error.without_url()
                ))
            })?;
        let status = response.status();
        if !status.is_success() {
            return Err(failed(format!("{address} answered {status}")));
        }
        let page = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.trim_start().starts_with("text/html"));
        if page {
            return Err(failed(format!(
                "{address} is a web page, not the dataset's files; set datasets.library_source in studio.toml to where the dataset zips are kept"
            )));
        }
        let mut body = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|error| {
                failed(format!(
                    "the download from {address} stopped part-way ({})",
                    error.without_url()
                ))
            })?;
            body.extend_from_slice(&chunk);
            if u64::try_from(body.len()).unwrap_or(u64::MAX) > limit {
                return Err(failed(format!(
                    "{address} holds more than the {limit} bytes of dataset storage left"
                )));
            }
        }
        Ok(body)
    }
}

pub(crate) fn unpack(
    body: Vec<u8>,
    address: &str,
    slug: &str,
    room: Room,
) -> Result<Vec<Unpacked>, ImportFailed> {
    if !body.starts_with(ZIP_MAGIC) {
        let name = address
            .split(['?', '#'])
            .next()
            .and_then(|path| path.rsplit('/').next())
            .and_then(RelativePath::new)
            .ok_or_else(|| failed(format!("{address} does not end in a file name")))?;
        if u64::try_from(body.len()).unwrap_or(u64::MAX) > room.max_file_bytes {
            return Err(failed(format!(
                "{} is larger than the biggest file the library keeps",
                name.as_str()
            )));
        }
        return Ok(vec![Unpacked {
            path: name,
            content: body,
        }]);
    }
    let broken = |error: zip::result::ZipError| {
        failed(format!(
            "the zip from {address} could not be read ({error})"
        ))
    };
    let mut archive = ZipArchive::new(Cursor::new(body)).map_err(broken)?;
    if archive.len() > MAX_ENTRIES {
        return Err(failed(format!(
            "the zip from {address} holds more than {MAX_ENTRIES} files"
        )));
    }
    let mut files = Vec::new();
    let mut total: u64 = 0;
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(broken)?;
        if entry.is_dir() {
            continue;
        }
        let Some(path) = entry
            .enclosed_name()
            .and_then(|path| path.to_str().map(|path| path.replace('\\', "/")))
            .and_then(|path| RelativePath::new(&path))
        else {
            continue;
        };
        let limit = room
            .max_file_bytes
            .min(room.left_bytes.saturating_sub(total));
        let mut content = Vec::new();
        entry
            .take(limit.saturating_add(1))
            .read_to_end(&mut content)
            .map_err(|error| {
                failed(format!(
                    "the zip from {address} could not be read ({error})"
                ))
            })?;
        let size = u64::try_from(content.len()).unwrap_or(u64::MAX);
        if size > limit {
            return Err(failed(format!(
                "{} in the zip from {address} does not fit in the dataset storage left",
                path.as_str()
            )));
        }
        total = total.saturating_add(size);
        files.push(Unpacked { path, content });
    }
    if files.is_empty() {
        return Err(failed(format!("the zip from {address} holds no files")));
    }
    let folder = format!("{slug}/");
    if files
        .iter()
        .all(|file| file.path.as_str().starts_with(&folder))
    {
        for file in &mut files {
            if let Some(inner) = file
                .path
                .as_str()
                .strip_prefix(&folder)
                .and_then(RelativePath::new)
            {
                file.path = inner;
            }
        }
    }
    Ok(files)
}

#[async_trait]
impl DatasetImports for Intake {
    async fn import(
        &self,
        by: PersonId,
        dataset: &DeclaredDataset,
    ) -> Result<Imported, ImportFailed> {
        let person = by.as_uuid();
        let slug = dataset.slug.to_string();
        if store::slug_taken(&self.pool, &slug)
            .await
            .map_err(IntakeError::from)?
        {
            return Ok(Imported::AlreadyPresent);
        }
        let address = self.address(dataset);
        let room = self.room(person).await?;
        let body = self.download(&address, room.left_bytes).await?;
        let files = {
            let address = address.clone();
            let slug = slug.clone();
            tokio::task::spawn_blocking(move || unpack(body, &address, &slug, room))
                .await
                .map_err(|error| failed(error.to_string()))??
        };
        let upload = Uuid::now_v7();
        let now = self.clock.now();
        store::insert_upload(&self.pool, upload, person, ORIGIN, now)
            .await
            .map_err(IntakeError::from)?;
        let kept = self
            .keep_library(person, upload, dataset, &address, files)
            .await;
        if kept.is_err()
            && let Err(error) = self.discard(upload).await
        {
            tracing::warn!(%upload, %error, "a failed library dataset's files could not be removed");
        }
        match kept {
            Err(_) if store::slug_taken(&self.pool, &slug).await.unwrap_or(false) => {
                Ok(Imported::AlreadyPresent)
            }
            kept => kept,
        }
    }
}

impl Intake {
    async fn keep_library(
        &self,
        person: Uuid,
        upload: Uuid,
        dataset: &DeclaredDataset,
        address: &str,
        files: Vec<Unpacked>,
    ) -> Result<Imported, ImportFailed> {
        let staging = self.shelf.staging(upload);
        for file in files {
            let target = staging.join(file.path.as_str());
            if let Some(parent) = target.parent() {
                tokio::fs::create_dir_all(parent)
                    .await
                    .map_err(IntakeError::from)?;
            }
            tokio::fs::write(&target, file.content)
                .await
                .map_err(IntakeError::from)?;
        }
        let details = Details {
            name: shortened(&dataset.name, MAX_NAME_CHARS),
            description: shortened(
                &format!(
                    "The dataset that library lab {} reads at ~/datasets/{}/.",
                    dataset.lab, dataset.slug
                ),
                MAX_DESCRIPTION_CHARS,
            ),
            source: shortened(&dataset.source_url, MAX_SOURCE_CHARS),
            licence: Some(shortened(&dataset.licence, MAX_LICENCE_CHARS))
                .filter(|licence| !licence.is_empty()),
            kind: Kind::Reva,
            personal_data: false,
            batches: Vec::new(),
        };
        let slug = dataset.slug.to_string();
        let now = self.clock.now();
        let saved = service::save_staged(
            &self.pool,
            &self.shelf,
            syncing::configured(&self.settings),
            now,
            person,
            upload,
            Target::Named(&details, &slug),
        )
        .await
        .map_err(IntakeError::from)?;
        store::insert_audit(
            &self.pool,
            saved.id,
            person,
            "imported",
            &format!("Added from {address} for library lab {}.", dataset.lab),
            now,
        )
        .await
        .map_err(IntakeError::from)?;
        Ok(Imported::Added {
            files: saved.files,
            bytes: saved.bytes,
        })
    }
}

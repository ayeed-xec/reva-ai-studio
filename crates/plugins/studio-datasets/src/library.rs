use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use sqlx::PgPool;
use studio_ports::datasets::{
    DatasetError, DatasetFile, DatasetLibrary, DatasetSlug, MountedDataset, SmallDataset, SmallText,
};
use studio_ports::roster::{BatchId, PersonId, Roster};
use uuid::Uuid;

use crate::config::Settings;
use crate::domain::{Kind, Viewer, Visibility};
use crate::files::{RelativePath, Shelf};
use crate::service::{count, signed, unsigned};
use crate::store::{self, MountRow};

pub struct Library {
    pool: PgPool,
    shelf: Shelf,
    claim: Option<String>,
    roster: Arc<dyn Roster>,
}

impl Library {
    pub fn new(pool: PgPool, settings: &Settings, roster: Arc<dyn Roster>) -> Self {
        Self {
            pool,
            shelf: Shelf::new(&settings.root),
            claim: settings.claim.clone(),
            roster,
        }
    }

    async fn viewer(&self, person: PersonId) -> Result<Viewer, DatasetError> {
        let batches = self
            .roster
            .batches_of(person)
            .await
            .map_err(|error| DatasetError::Unavailable(error.to_string()))?
            .into_iter()
            .map(BatchId::as_uuid)
            .collect::<BTreeSet<_>>();
        Ok(Viewer {
            id: person.as_uuid(),
            batches,
            moderates: false,
        })
    }

    async fn usable(
        &self,
        person: PersonId,
        rows: Vec<MountRow>,
    ) -> Result<Vec<(MountRow, bool)>, DatasetError> {
        let viewer = self.viewer(person).await?;
        let reva: Vec<Uuid> = rows
            .iter()
            .filter(|row| Kind::parse(&row.kind) == Kind::Reva)
            .map(|row| row.id)
            .collect();
        let mut audiences: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        if !reva.is_empty() {
            for (dataset, batch) in store::audiences(&self.pool, &reva)
                .await
                .map_err(unavailable)?
            {
                audiences.entry(dataset).or_default().push(batch);
            }
        }
        Ok(rows
            .into_iter()
            .map(|row| {
                let seen = Visibility {
                    owner: row.owner_id,
                    kind: Kind::parse(&row.kind),
                    hidden: row.hidden,
                    audience: audiences.get(&row.id).map_or(&[], Vec::as_slice),
                }
                .seen_by(&viewer);
                (row, seen)
            })
            .collect())
    }
}

fn unavailable(error: impl std::fmt::Display) -> DatasetError {
    DatasetError::Unavailable(error.to_string())
}

fn mounted(row: MountRow) -> Result<MountedDataset, DatasetError> {
    Ok(MountedDataset {
        slug: DatasetSlug::new(row.slug).map_err(unavailable)?,
        folder: row.folder,
        version: count(row.version),
    })
}

#[async_trait]
impl DatasetLibrary for Library {
    async fn notebook_datasets(
        &self,
        person: PersonId,
    ) -> Result<Vec<MountedDataset>, DatasetError> {
        let rows = store::notebook_mounts(&self.pool, person.as_uuid())
            .await
            .map_err(unavailable)?;
        self.usable(person, rows)
            .await?
            .into_iter()
            .filter(|(_, seen)| *seen)
            .map(|(row, _)| mounted(row))
            .collect()
    }

    async fn attachable(
        &self,
        person: PersonId,
        slugs: &[DatasetSlug],
    ) -> Result<Vec<MountedDataset>, DatasetError> {
        let wanted: Vec<String> = slugs.iter().map(ToString::to_string).collect();
        let rows = store::mounts_by_slug(&self.pool, &wanted)
            .await
            .map_err(unavailable)?;
        let mut usable: HashMap<String, MountRow> = self
            .usable(person, rows)
            .await?
            .into_iter()
            .filter(|(_, seen)| *seen)
            .map(|(row, _)| (row.slug.clone(), row))
            .collect();
        let needs_copy = self.claim.is_some();
        slugs
            .iter()
            .map(|slug| {
                let row = usable
                    .remove(&slug.to_string())
                    .ok_or_else(|| DatasetError::NotVisible(slug.clone()))?;
                if needs_copy && !row.ready {
                    return Err(DatasetError::NotReady(slug.clone()));
                }
                mounted(row)
            })
            .collect()
    }

    async fn visible(
        &self,
        person: PersonId,
        slugs: &[DatasetSlug],
    ) -> Result<Vec<MountedDataset>, DatasetError> {
        let wanted: Vec<String> = slugs.iter().map(ToString::to_string).collect();
        let rows = store::mounts_by_slug(&self.pool, &wanted)
            .await
            .map_err(unavailable)?;
        self.usable(person, rows)
            .await?
            .into_iter()
            .filter(|(_, seen)| *seen)
            .map(|(row, _)| mounted(row))
            .collect()
    }

    async fn files(&self, dataset: &MountedDataset) -> Result<Vec<DatasetFile>, DatasetError> {
        let folder = RelativePath::new(&dataset.folder).ok_or_else(|| {
            DatasetError::Unavailable(format!("{} is not a folder", dataset.folder))
        })?;
        Ok(self
            .shelf
            .listing(self.shelf.folder(folder.as_str()))
            .await
            .map_err(unavailable)?
            .into_iter()
            .map(|file| DatasetFile {
                path: file.path,
                bytes: file.bytes,
            })
            .collect())
    }

    async fn read(
        &self,
        dataset: &MountedDataset,
        path: &str,
        max_bytes: u64,
    ) -> Result<Option<Vec<u8>>, DatasetError> {
        let (Some(folder), Some(path)) =
            (RelativePath::new(&dataset.folder), RelativePath::new(path))
        else {
            return Ok(None);
        };
        match self
            .shelf
            .read_small(
                self.shelf.folder(folder.as_str()).join(path.as_str()),
                max_bytes,
            )
            .await
        {
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::IsADirectory
                ) =>
            {
                Ok(None)
            }
            read => read.map_err(unavailable),
        }
    }

    async fn small_text_datasets(
        &self,
        person: PersonId,
        max_bytes: u64,
    ) -> Result<Vec<SmallDataset>, DatasetError> {
        Ok(
            store::small_text_datasets(&self.pool, person.as_uuid(), signed(max_bytes))
                .await
                .map_err(unavailable)?
                .into_iter()
                .map(|row| SmallDataset {
                    id: row.id,
                    name: row.name,
                    version: count(row.version),
                    bytes: unsigned(row.bytes),
                    created_at: row.created_at,
                })
                .collect(),
        )
    }

    async fn small_text(
        &self,
        person: PersonId,
        dataset: Uuid,
        max_bytes: u64,
    ) -> Result<Option<SmallText>, DatasetError> {
        let rows = store::small_text_datasets(&self.pool, person.as_uuid(), signed(max_bytes))
            .await
            .map_err(unavailable)?;
        let Some(row) = rows.into_iter().find(|row| row.id == dataset) else {
            return Ok(None);
        };
        let folder: PathBuf = self.shelf.folder(&row.folder);
        let files = self
            .shelf
            .listing(folder.clone())
            .await
            .map_err(unavailable)?;
        let [file] = files.as_slice() else {
            return Ok(None);
        };
        let Some(bytes) = self
            .shelf
            .read_small(folder.join(&file.path), max_bytes)
            .await
            .map_err(unavailable)?
        else {
            return Ok(None);
        };
        let content = String::from_utf8(bytes)
            .map_err(|_| DatasetError::Unavailable(format!("{} is not UTF-8 text", row.name)))?;
        Ok(Some(SmallText {
            name: row.name,
            version: count(row.version),
            content,
        }))
    }

    fn claim(&self) -> Option<String> {
        self.claim.clone()
    }
}

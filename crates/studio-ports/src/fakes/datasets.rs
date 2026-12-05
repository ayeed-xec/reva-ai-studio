use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use async_trait::async_trait;
use uuid::Uuid;

use super::{Faults, lock};
use crate::datasets::{
    DatasetError, DatasetFile, DatasetImports, DatasetLibrary, DatasetSlug, DeclaredDataset,
    ImportFailed, Imported, MountedDataset, SmallDataset, SmallText,
};
use crate::roster::PersonId;

/// A dataset library kept in memory, filled by [`InMemoryDatasets::add_to_notebook`],
/// [`InMemoryDatasets::share`] and [`InMemoryDatasets::keep_small`].
///
/// ```
/// use studio_ports::datasets::{DatasetLibrary, DatasetSlug, MountedDataset};
/// use studio_ports::fakes::InMemoryDatasets;
/// use studio_ports::roster::PersonId;
/// use uuid::Uuid;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let library = InMemoryDatasets::new();
/// let person = PersonId::from_uuid(Uuid::nil());
/// let quiz = MountedDataset { slug: DatasetSlug::new("quiz")?, folder: "q/v1".to_owned(), version: 1 };
/// library.add_to_notebook(person, quiz.clone());
/// assert_eq!(library.notebook_datasets(person).await?, vec![quiz]);
/// # Ok(())
/// # }
/// ```
pub struct InMemoryDatasets {
    notebooks: Mutex<BTreeMap<PersonId, Vec<MountedDataset>>>,
    shared: Mutex<BTreeMap<PersonId, Vec<MountedDataset>>>,
    small: Mutex<BTreeMap<PersonId, Vec<(SmallDataset, String)>>>,
    copying: Mutex<BTreeSet<DatasetSlug>>,
    files: Mutex<BTreeMap<String, BTreeMap<String, Vec<u8>>>>,
    imported: Mutex<BTreeSet<DatasetSlug>>,
    refused: Mutex<BTreeMap<DatasetSlug, String>>,
    claim: Option<String>,
    faults: Faults<DatasetError>,
}

impl InMemoryDatasets {
    /// A library with no datasets and no cluster claim.
    #[must_use]
    pub fn new() -> Self {
        Self {
            notebooks: Mutex::new(BTreeMap::new()),
            shared: Mutex::new(BTreeMap::new()),
            small: Mutex::new(BTreeMap::new()),
            copying: Mutex::new(BTreeSet::new()),
            files: Mutex::new(BTreeMap::new()),
            imported: Mutex::new(BTreeSet::new()),
            refused: Mutex::new(BTreeMap::new()),
            claim: None,
            faults: Faults::new(),
        }
    }

    /// The same library, with its files on the cluster claim `claim`.
    #[must_use]
    pub fn on_claim(mut self, claim: &str) -> Self {
        self.claim = Some(claim.to_owned());
        self
    }

    /// Adds `dataset` to the notebook of `person`.
    pub fn add_to_notebook(&self, person: PersonId, dataset: MountedDataset) {
        lock(&self.notebooks)
            .entry(person)
            .or_default()
            .push(dataset);
    }

    /// Lets `person` attach `dataset` to a job.
    pub fn share(&self, person: PersonId, dataset: MountedDataset) {
        lock(&self.shared).entry(person).or_default().push(dataset);
    }

    /// Gives `person` a small text dataset holding `content`.
    pub fn keep_small(&self, person: PersonId, dataset: SmallDataset, content: &str) {
        lock(&self.small)
            .entry(person)
            .or_default()
            .push((dataset, content.to_owned()));
    }

    /// Puts a file holding `content` at `path` in the folder of `dataset`.
    pub fn put_file(&self, dataset: &MountedDataset, path: &str, content: &[u8]) {
        lock(&self.files)
            .entry(dataset.folder.clone())
            .or_default()
            .insert(path.to_owned(), content.to_vec());
    }

    /// Makes every import of `slug` fail, saying `why`.
    pub fn refuse_import(&self, slug: &DatasetSlug, why: &str) {
        lock(&self.refused).insert(slug.clone(), why.to_owned());
    }

    /// The slugs imported so far.
    #[must_use]
    pub fn imported(&self) -> Vec<DatasetSlug> {
        lock(&self.imported).iter().cloned().collect()
    }

    /// Marks `slug` as still being copied to the cluster, so jobs that name it wait.
    pub fn copying(&self, slug: &DatasetSlug) {
        lock(&self.copying).insert(slug.clone());
    }

    /// Marks `slug` as copied to the cluster again.
    pub fn copied(&self, slug: &DatasetSlug) {
        lock(&self.copying).remove(slug);
    }

    /// The latency and failures applied to each call.
    #[must_use]
    pub fn faults(&self) -> &Faults<DatasetError> {
        &self.faults
    }
}

impl Default for InMemoryDatasets {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl DatasetLibrary for InMemoryDatasets {
    async fn notebook_datasets(
        &self,
        person: PersonId,
    ) -> Result<Vec<MountedDataset>, DatasetError> {
        self.faults.admit().await?;
        Ok(lock(&self.notebooks)
            .get(&person)
            .cloned()
            .unwrap_or_default())
    }

    async fn attachable(
        &self,
        person: PersonId,
        slugs: &[DatasetSlug],
    ) -> Result<Vec<MountedDataset>, DatasetError> {
        self.faults.admit().await?;
        let shared = lock(&self.shared).get(&person).cloned().unwrap_or_default();
        let copying = lock(&self.copying).clone();
        slugs
            .iter()
            .map(|slug| {
                let found = shared
                    .iter()
                    .find(|dataset| &dataset.slug == slug)
                    .cloned()
                    .ok_or_else(|| DatasetError::NotVisible(slug.clone()))?;
                if copying.contains(slug) {
                    return Err(DatasetError::NotReady(slug.clone()));
                }
                Ok(found)
            })
            .collect()
    }

    async fn visible(
        &self,
        person: PersonId,
        slugs: &[DatasetSlug],
    ) -> Result<Vec<MountedDataset>, DatasetError> {
        self.faults.admit().await?;
        Ok(lock(&self.shared)
            .get(&person)
            .into_iter()
            .flatten()
            .filter(|dataset| slugs.contains(&dataset.slug))
            .cloned()
            .collect())
    }

    async fn files(&self, dataset: &MountedDataset) -> Result<Vec<DatasetFile>, DatasetError> {
        self.faults.admit().await?;
        Ok(lock(&self.files)
            .get(&dataset.folder)
            .into_iter()
            .flatten()
            .map(|(path, content)| DatasetFile {
                path: path.clone(),
                bytes: u64::try_from(content.len()).unwrap_or(u64::MAX),
            })
            .collect())
    }

    async fn read(
        &self,
        dataset: &MountedDataset,
        path: &str,
        max_bytes: u64,
    ) -> Result<Option<Vec<u8>>, DatasetError> {
        self.faults.admit().await?;
        Ok(lock(&self.files)
            .get(&dataset.folder)
            .and_then(|files| files.get(path))
            .filter(|content| u64::try_from(content.len()).is_ok_and(|size| size <= max_bytes))
            .cloned())
    }

    async fn small_text_datasets(
        &self,
        person: PersonId,
        max_bytes: u64,
    ) -> Result<Vec<SmallDataset>, DatasetError> {
        self.faults.admit().await?;
        Ok(lock(&self.small)
            .get(&person)
            .into_iter()
            .flatten()
            .filter(|(dataset, _)| dataset.bytes <= max_bytes)
            .map(|(dataset, _)| dataset.clone())
            .collect())
    }

    async fn small_text(
        &self,
        person: PersonId,
        dataset: Uuid,
        max_bytes: u64,
    ) -> Result<Option<SmallText>, DatasetError> {
        self.faults.admit().await?;
        Ok(lock(&self.small)
            .get(&person)
            .into_iter()
            .flatten()
            .find(|(kept, _)| kept.id == dataset && kept.bytes <= max_bytes)
            .map(|(kept, content)| SmallText {
                name: kept.name.clone(),
                version: kept.version,
                content: content.clone(),
            }))
    }

    fn claim(&self) -> Option<String> {
        self.claim.clone()
    }
}

#[async_trait]
impl DatasetImports for InMemoryDatasets {
    async fn import(
        &self,
        _by: PersonId,
        dataset: &DeclaredDataset,
    ) -> Result<Imported, ImportFailed> {
        if let Some(why) = lock(&self.refused).get(&dataset.slug) {
            return Err(ImportFailed(why.clone()));
        }
        Ok(if lock(&self.imported).insert(dataset.slug.clone()) {
            Imported::Added { files: 1, bytes: 0 }
        } else {
            Imported::AlreadyPresent
        })
    }
}

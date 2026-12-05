//! The dataset library, as notebooks, fine-tuning and the queue read it.

use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::roster::PersonId;
use crate::value::{InvalidValue, text_value};

/// Answers which datasets a person may use, and where their files are.
///
/// Every answer applies the library's visibility rules: a person only gets datasets they can
/// see on the Datasets page, and never a hidden one they do not own.
///
/// ```
/// use studio_ports::datasets::DatasetLibrary;
/// use studio_ports::fakes::InMemoryDatasets;
/// use studio_ports::roster::PersonId;
/// use uuid::Uuid;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let library = InMemoryDatasets::new();
/// let person = PersonId::from_uuid(Uuid::nil());
/// assert!(library.notebook_datasets(person).await?.is_empty());
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait DatasetLibrary: Send + Sync {
    /// The datasets `person` added to their notebook and may still see, each at its newest
    /// version.
    async fn notebook_datasets(
        &self,
        person: PersonId,
    ) -> Result<Vec<MountedDataset>, DatasetError>;

    /// The datasets named by `slugs`, each at its newest version, refusing any that `person`
    /// may not see.
    async fn attachable(
        &self,
        person: PersonId,
        slugs: &[DatasetSlug],
    ) -> Result<Vec<MountedDataset>, DatasetError>;

    /// The datasets named by `slugs` that `person` may see, each at its newest version, leaving
    /// out the ones they may not see. Unlike [`DatasetLibrary::attachable`], a dataset still
    /// being copied to the GPU cluster is included.
    async fn visible(
        &self,
        person: PersonId,
        slugs: &[DatasetSlug],
    ) -> Result<Vec<MountedDataset>, DatasetError>;

    /// The files of one dataset version, with their paths inside its folder.
    async fn files(&self, dataset: &MountedDataset) -> Result<Vec<DatasetFile>, DatasetError>;

    /// The content of the file at `path` in one dataset version, or nothing when the version has
    /// no such file or it is larger than `max_bytes`.
    async fn read(
        &self,
        dataset: &MountedDataset,
        path: &str,
        max_bytes: u64,
    ) -> Result<Option<Vec<u8>>, DatasetError>;

    /// The person's own datasets that are one JSON Lines file of at most `max_bytes`.
    async fn small_text_datasets(
        &self,
        person: PersonId,
        max_bytes: u64,
    ) -> Result<Vec<SmallDataset>, DatasetError>;

    /// The text of one of the datasets [`DatasetLibrary::small_text_datasets`] lists, or
    /// nothing when it is not one of them.
    async fn small_text(
        &self,
        person: PersonId,
        dataset: Uuid,
        max_bytes: u64,
    ) -> Result<Option<SmallText>, DatasetError>;

    /// The cluster claim that holds the library's files, when the studio has one.
    fn claim(&self) -> Option<String>;
}

/// The short name a dataset is mounted under, such as `quiz-answers`: 1 to 63 lowercase
/// letters, digits or `-`, starting with a letter or digit.
///
/// ```
/// use studio_ports::datasets::DatasetSlug;
///
/// assert!(DatasetSlug::new("quiz-answers").is_ok());
/// assert!(DatasetSlug::new("../etc").is_err());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DatasetSlug(String);

impl DatasetSlug {
    /// Accepts a slug that is safe to use as one folder name.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidValue`] when `value` breaks the rules above.
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        let starts_well = value
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
        let allowed = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
        if starts_well && value.len() <= 63 && value.bytes().all(allowed) {
            Ok(Self(value))
        } else {
            Err(InvalidValue::new(
                "dataset slug",
                value,
                "it must be 1 to 63 lowercase letters, digits or '-', starting with a letter or digit",
            ))
        }
    }
}

text_value!(DatasetSlug);

/// One dataset version as a workload mounts it: read-only at `~/datasets/<slug>/` in a
/// notebook, or at `/datasets/<slug>/` in a job.
///
/// ```
/// use studio_ports::datasets::{DatasetSlug, MountedDataset};
///
/// let mounted = MountedDataset {
///     slug: DatasetSlug::new("quiz-answers")?,
///     folder: "0193a1c4-5b6e-7c00-8d00-0000000000d1/v2".to_owned(),
///     version: 2,
/// };
/// assert_eq!(mounted.version, 2);
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountedDataset {
    /// The folder name the files appear under.
    pub slug: DatasetSlug,
    /// The folder holding the version's files, relative to the library's root.
    pub folder: String,
    /// The version number.
    pub version: u32,
}

/// One file of a dataset version.
///
/// ```
/// use studio_ports::datasets::DatasetFile;
///
/// let file = DatasetFile { path: "images/cat.png".to_owned(), bytes: 2_048 };
/// assert_eq!(file.bytes, 2_048);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatasetFile {
    /// The path inside the version's folder, with `/` between folders.
    pub path: String,
    /// The file's size.
    pub bytes: u64,
}

/// Adds the datasets that library labs declare to the dataset library.
#[async_trait]
pub trait DatasetImports: Send + Sync {
    /// Fetches `dataset` and keeps it as a Shared (REVA) dataset named by its slug, owned by
    /// `by`, or leaves the library alone when a dataset with that slug is already there.
    ///
    /// # Errors
    ///
    /// Returns [`ImportFailed`] with a sentence that says why the dataset was not added.
    async fn import(
        &self,
        by: PersonId,
        dataset: &DeclaredDataset,
    ) -> Result<Imported, ImportFailed>;
}

/// A dataset as a library lab's manifest declares it.
///
/// ```
/// use studio_ports::datasets::{DatasetSlug, DeclaredDataset};
///
/// let declared = DeclaredDataset {
///     slug: DatasetSlug::new("tiny-shapes")?,
///     name: "Tiny shapes".to_owned(),
///     source_url: "https://example.org/tiny-shapes.zip".to_owned(),
///     licence: "CC0-1.0".to_owned(),
///     lab: "DEMO-01".to_owned(),
/// };
/// assert_eq!(declared.slug.to_string(), "tiny-shapes");
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredDataset {
    /// The slug the lab's notebook reads it under.
    pub slug: DatasetSlug,
    /// Its name.
    pub name: String,
    /// Where it comes from.
    pub source_url: String,
    /// Its licence.
    pub licence: String,
    /// The library lab that declares it.
    pub lab: String,
}

/// What an import did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Imported {
    /// The dataset was added with this many files and bytes.
    Added {
        /// The number of files.
        files: u32,
        /// Their total size.
        bytes: u64,
    },
    /// A dataset with the same slug was already in the library, so nothing changed.
    AlreadyPresent,
}

/// Why a declared dataset was not added, in a sentence for an administrator.
///
/// ```
/// use studio_ports::datasets::ImportFailed;
///
/// assert_eq!(ImportFailed("the address answered 404".to_owned()).to_string(), "the address answered 404");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct ImportFailed(pub String);

/// A dataset small enough for a class fine-tuning run.
///
/// ```
/// use studio_ports::datasets::SmallDataset;
/// use time::OffsetDateTime;
/// use uuid::Uuid;
///
/// let dataset = SmallDataset {
///     id: Uuid::nil(),
///     name: "Quiz answers".to_owned(),
///     version: 1,
///     bytes: 20_480,
///     created_at: OffsetDateTime::UNIX_EPOCH,
/// };
/// assert_eq!(dataset.bytes, 20_480);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmallDataset {
    /// The dataset's id in the library.
    pub id: Uuid,
    /// The name the person gave it.
    pub name: String,
    /// The newest version.
    pub version: u32,
    /// The size of the newest version.
    pub bytes: u64,
    /// When the newest version was added.
    pub created_at: OffsetDateTime,
}

/// The text of a small dataset.
///
/// ```
/// use studio_ports::datasets::SmallText;
///
/// let text = SmallText {
///     name: "Quiz answers".to_owned(),
///     version: 1,
///     content: "{\"text\": \"Q: 2+2? A: 4\"}\n".to_owned(),
/// };
/// assert!(text.content.ends_with('\n'));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmallText {
    /// The name the person gave the dataset.
    pub name: String,
    /// The version the text comes from.
    pub version: u32,
    /// The file's content.
    pub content: String,
}

/// Why the library could not answer.
///
/// ```
/// use studio_ports::datasets::{DatasetError, DatasetSlug};
///
/// let error = DatasetError::NotVisible(DatasetSlug::new("quiz-answers")?);
/// assert!(error.to_string().contains("quiz-answers"));
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DatasetError {
    /// The library's records or files could not be read.
    #[error("the dataset library could not be read ({0}); try again in a minute")]
    Unavailable(String),
    /// The person may not use this dataset, or it does not exist.
    #[error("there is no dataset called {0} that you can use; check the name on the Datasets page")]
    NotVisible(DatasetSlug),
    /// The newest version is still being copied to the GPU cluster.
    #[error(
        "the dataset {0} is still being copied to the GPU cluster; it is usually ready for GPU jobs within a few minutes, and its page on Datasets says when"
    )]
    NotReady(DatasetSlug),
}

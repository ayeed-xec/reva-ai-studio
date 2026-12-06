use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use sqlx::PgPool;
use studio_plugin::Clock;
use uuid::Uuid;

use crate::config::Settings;
use crate::domain::{
    self, Kind, MAX_DESCRIPTION_CHARS, MAX_LICENCE_CHARS, MAX_NAME_CHARS, MAX_SOURCE_CHARS,
};
use crate::error::DatasetsError;
use crate::files::Shelf;
use crate::service::{self, Details, Space, Target};
use crate::store;
use crate::syncing;

const KAGGLE: &str = "kaggle";
const FALLBACK_NAME: &str = "Imported dataset";
const NO_SPACE: &str = "You have used all of your dataset storage. Delete a dataset you no longer need, or ask for more storage on the Datasets page.";

#[derive(Clone)]
pub struct Intake {
    pub(crate) pool: PgPool,
    pub(crate) shelf: Shelf,
    pub(crate) settings: Settings,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) http: reqwest::Client,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub left_bytes: u64,
    pub max_file_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub id: Uuid,
    pub folder: PathBuf,
    pub room: Room,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntakeDetails {
    pub name: String,
    pub description: String,
    pub source: String,
    pub licence: Option<String>,
    pub in_notebook: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub id: Uuid,
    pub slug: String,
    pub version: u32,
    pub bytes: u64,
    pub files: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum IntakeError {
    #[error("{0}")]
    TooLarge(String),
    #[error("{0}")]
    Refused(String),
    #[error("the dataset library could not be read or saved: {0}")]
    Unavailable(String),
}

impl From<DatasetsError> for IntakeError {
    fn from(error: DatasetsError) -> Self {
        match error {
            DatasetsError::TooLarge(message) => Self::TooLarge(message),
            DatasetsError::Invalid(message)
            | DatasetsError::Refused(message)
            | DatasetsError::NotAllowed(message) => Self::Refused(message),
            other => Self::Unavailable(other.to_string()),
        }
    }
}

impl From<sqlx::Error> for IntakeError {
    fn from(error: sqlx::Error) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<io::Error> for IntakeError {
    fn from(error: io::Error) -> Self {
        Self::Unavailable(error.to_string())
    }
}

pub(crate) fn shortened(text: &str, limit: usize) -> String {
    text.trim()
        .chars()
        .take(limit)
        .collect::<String>()
        .trim()
        .to_owned()
}

impl Intake {
    pub fn new(pool: PgPool, settings: &Settings, clock: Arc<dyn Clock>) -> Self {
        Self {
            pool,
            shelf: Shelf::new(&settings.root),
            settings: settings.clone(),
            clock,
            http: reqwest::Client::new(),
        }
    }

    async fn space(&self, person: Uuid) -> Result<Space, IntakeError> {
        let base = store::base_gib(&self.pool, person)
            .await?
            .map_or(self.settings.student_gib, service::count);
        let mut connection = self.pool.acquire().await?;
        Ok(service::space_of(&mut connection, person, base).await?)
    }

    pub async fn room(&self, person: Uuid) -> Result<Room, IntakeError> {
        let space = self.space(person).await?;
        Ok(Room {
            left_bytes: space.left(),
            max_file_bytes: self.settings.max_file_bytes,
        })
    }

    pub async fn open(&self, person: Uuid) -> Result<Opened, IntakeError> {
        let room = self.room(person).await?;
        if room.left_bytes == 0 {
            return Err(IntakeError::TooLarge(NO_SPACE.to_owned()));
        }
        let id = Uuid::now_v7();
        store::insert_upload(&self.pool, id, person, KAGGLE, self.clock.now()).await?;
        self.shelf.open_staging(id).await?;
        Ok(Opened {
            id,
            folder: self.shelf.staging(id),
            room,
        })
    }

    pub async fn keep(
        &self,
        person: Uuid,
        opened: Uuid,
        details: IntakeDetails,
    ) -> Result<Kept, IntakeError> {
        let staged = match self.shelf.listing(self.shelf.staging(opened)).await {
            Ok(staged) => staged,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        let space = self.space(person).await?;
        let max_file = self.settings.max_file_bytes;
        let total: u64 = staged.iter().map(|file| file.bytes).sum();
        if staged.iter().any(|file| file.bytes > max_file) || total > space.left() {
            return Err(service::too_large(space.left(), max_file).into());
        }
        let in_notebook = details.in_notebook;
        let name = shortened(&domain::clean_text(&details.name), MAX_NAME_CHARS);
        let licence = details
            .licence
            .map(|licence| shortened(&licence, MAX_LICENCE_CHARS))
            .filter(|licence| !licence.is_empty());
        let details = Details {
            name: if name.is_empty() {
                FALLBACK_NAME.to_owned()
            } else {
                name
            },
            description: shortened(&details.description, MAX_DESCRIPTION_CHARS),
            source: shortened(&details.source, MAX_SOURCE_CHARS),
            licence,
            kind: Kind::Private,
            personal_data: false,
            batches: Vec::new(),
        };
        let saved = service::save_staged(
            &self.pool,
            &self.shelf,
            syncing::configured(&self.settings),
            self.clock.now(),
            person,
            opened,
            Target::New(&details),
        )
        .await?;
        if in_notebook {
            store::add_to_notebook(&self.pool, person, saved.id, self.clock.now()).await?;
        }
        Ok(Kept {
            id: saved.id,
            slug: saved.slug.unwrap_or_default(),
            version: saved.version,
            bytes: saved.bytes,
            files: saved.files,
        })
    }

    pub async fn discard(&self, opened: Uuid) -> Result<(), IntakeError> {
        store::delete_upload(&self.pool, opened).await?;
        self.shelf.discard(opened).await?;
        Ok(())
    }
}

use std::error::Error;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::{Method, StatusCode, header};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use sqlx::PgPool;
use studio_auth::sealed::SealedSecrets;
use studio_auth::secret::SecretSource;
use studio_db::TestDb;
use studio_kaggle::{
    DatasetShelf, FolderError, GPU, Kaggle, KaggleConfig, Kept, LabNotebook, NewDataset,
    NotebookFolders, Opened, Room, Settings, ShelfError, USE,
};
use studio_plugin::{
    Caller, Clock, EventBus, ManualClock, Permission, Plugin, PluginState, UserId,
};
use studio_ports::fakes::InMemoryBlobStore;
use time::OffsetDateTime;
use tower::ServiceExt;
use uuid::Uuid;

use crate::fake::FakeKaggle;

pub type TestResult = Result<(), Box<dyn Error>>;

pub const ROOM_BYTES: u64 = 1_024 * 1_024 * 1_024;
const MONDAY_NINE_AM: i64 = 1_796_115_600;

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub type KeptFiles = Vec<(NewDataset, Vec<(String, Vec<u8>)>)>;

pub struct Shelf {
    root: PathBuf,
    pool: PgPool,
    pub kept: Mutex<KeptFiles>,
    pub discarded: Mutex<Vec<Uuid>>,
}

fn files_in(folder: &std::path::Path, prefix: &str) -> std::io::Result<Vec<(String, Vec<u8>)>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if entry.file_type()?.is_dir() {
            found.extend(files_in(&entry.path(), &format!("{name}/"))?);
        } else {
            found.push((name, std::fs::read(entry.path())?));
        }
    }
    found.sort();
    Ok(found)
}

#[async_trait]
impl DatasetShelf for Shelf {
    async fn room(&self, _person: Uuid) -> Result<Room, ShelfError> {
        Ok(Room {
            left_bytes: ROOM_BYTES,
            max_file_bytes: ROOM_BYTES,
        })
    }

    async fn open(&self, person: Uuid) -> Result<Opened, ShelfError> {
        let id = Uuid::now_v7();
        let folder = self.root.join(id.simple().to_string());
        std::fs::create_dir_all(&folder)
            .map_err(|error| ShelfError::Unavailable(error.to_string()))?;
        Ok(Opened {
            id,
            folder,
            room: self.room(person).await?,
        })
    }

    async fn keep(
        &self,
        person: Uuid,
        opened: Uuid,
        dataset: NewDataset,
    ) -> Result<Kept, ShelfError> {
        let files = files_in(&self.root.join(opened.simple().to_string()), "")
            .map_err(|error| ShelfError::Unavailable(error.to_string()))?;
        let bytes = files.iter().map(|(_, content)| content.len() as u64).sum();
        let count = u32::try_from(files.len()).unwrap_or(u32::MAX);
        let id = Uuid::now_v7();
        let slug = format!("iris-species-{}", lock(&self.kept).len() + 1);
        sqlx::query(
            "INSERT INTO datasets_entries (id, slug, owner_id, kind, name, description, source, personal_data, created_at, updated_at) VALUES ($1, $2, $3, 'private', $4, '', '', false, now(), now())",
        )
        .bind(id)
        .bind(&slug)
        .bind(person)
        .bind(&dataset.name)
        .execute(&self.pool)
        .await
        .map_err(|error| ShelfError::Unavailable(error.to_string()))?;
        lock(&self.kept).push((dataset, files));
        Ok(Kept {
            id,
            slug,
            bytes,
            files: count,
        })
    }

    async fn discard(&self, opened: Uuid) -> Result<(), ShelfError> {
        lock(&self.discarded).push(opened);
        Ok(())
    }
}

#[derive(Default)]
pub struct Folders {
    pub running: Mutex<bool>,
    pub written: Mutex<Vec<(Uuid, String, Vec<u8>)>>,
}

pub fn notebook_text() -> String {
    json!({
        "cells": [{ "cell_type": "code", "source": ["import pandas as pd\n"], "metadata": {}, "outputs": [], "execution_count": null }],
        "metadata": {},
        "nbformat": 4,
        "nbformat_minor": 5
    })
    .to_string()
}

#[async_trait]
impl NotebookFolders for Folders {
    async fn notebook(&self, _person: Uuid, _lab: Uuid) -> Result<LabNotebook, FolderError> {
        let running = *lock(&self.running);
        Ok(LabNotebook {
            title: "Lab 3: Iris Classifier".to_owned(),
            file_name: "lab.ipynb".to_owned(),
            on_server: true,
            text: running.then(notebook_text),
        })
    }

    async fn put_file(
        &self,
        _person: Uuid,
        lab: Uuid,
        path: &str,
        bytes: &[u8],
    ) -> Result<(), FolderError> {
        if !*lock(&self.running) {
            return Err(FolderError::NotRunning);
        }
        lock(&self.written).push((lab, path.to_owned(), bytes.to_vec()));
        Ok(())
    }
}

pub struct Studio {
    pub kaggle: FakeKaggle,
    pub clock: Arc<ManualClock>,
    pub plugin: Arc<Kaggle>,
    pub state: PluginState,
    pub shelf: Arc<Shelf>,
    pub folders: Arc<Folders>,
    pub key_file: PathBuf,
    scratch: PathBuf,
    app: Router,
    database: TestDb,
}

impl Drop for Studio {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

pub struct Person {
    pub caller: Caller,
    pub id: Uuid,
}

pub struct Answer {
    pub status: StatusCode,
    pub body: Value,
}

pub async fn studio() -> Result<Studio, Box<dyn Error>> {
    studio_with(Vec::new()).await
}

pub async fn studio_with(zip: Vec<u8>) -> Result<Studio, Box<dyn Error>> {
    let database = TestDb::new().await?;
    let kaggle = FakeKaggle::start(zip).await?;
    let scratch = std::env::temp_dir().join(format!("kaggle-{}", Uuid::now_v7().simple()));
    std::fs::create_dir_all(&scratch)?;
    let key_file = scratch.join("secrets.key");
    let config: KaggleConfig = toml::from_str(&format!(
        "api_url = \"{base}/api/v1\"\nsite_url = \"https://www.kaggle.com/\"\nmax_output_mib = 1\n",
        base = kaggle.url
    ))?;
    let secrets: Arc<dyn SecretSource> =
        Arc::new(SealedSecrets::open(database.db().pool().clone(), &key_file).await?);
    let shelf = Arc::new(Shelf {
        root: scratch.join("shelf"),
        pool: database.db().pool().clone(),
        kept: Mutex::new(Vec::new()),
        discarded: Mutex::new(Vec::new()),
    });
    let folders = Arc::new(Folders::default());
    let plugin = Arc::new(Kaggle::new(
        Settings::try_from(config)?,
        secrets,
        shelf.clone(),
        folders.clone(),
        Arc::new(InMemoryBlobStore::new()),
    )?);
    let clock = Arc::new(ManualClock::starting_at(
        OffsetDateTime::from_unix_timestamp(MONDAY_NINE_AM)?,
    ));
    let shared_clock: Arc<dyn Clock> = clock.clone();
    let state = PluginState::new(database.db().clone(), EventBus::new([]), shared_clock);
    let routes = plugin
        .routes()
        .into_iter()
        .fold(Router::new(), |router, route| {
            let permission = route.permission();
            router.route(
                route.path(),
                route
                    .into_handler()
                    .route_layer(from_fn(move |request, next| {
                        require(permission, request, next)
                    })),
            )
        });
    let app = Router::new().nest("/api/kaggle", routes.with_state(state.clone()));
    Ok(Studio {
        kaggle,
        clock,
        plugin,
        state,
        shelf,
        folders,
        key_file,
        scratch,
        app,
        database,
    })
}

async fn require(permission: Permission, request: Request, next: Next) -> Response {
    let permitted = request
        .extensions()
        .get::<Caller>()
        .is_some_and(|caller| caller.holds(permission));
    if permitted {
        next.run(request).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    }
}

impl Studio {
    pub fn pool(&self) -> &PgPool {
        self.database.db().pool()
    }

    pub async fn person(&self) -> Result<Person, Box<dyn Error>> {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, 'Fixture student')")
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(Person {
            caller: Caller::new(UserId::from_uuid(id), [USE, GPU]),
            id,
        })
    }

    pub async fn send(
        &self,
        person: &Person,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Answer, Box<dyn Error>> {
        let builder = Request::builder()
            .method(method)
            .uri(format!("/api/kaggle{path}"))
            .extension(person.caller.clone());
        let request = match body {
            Some(body) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(body)?))?,
            None => builder.body(Body::empty())?,
        };
        let response = self.app.clone().oneshot(request).await?;
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await?;
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
        };
        Ok(Answer { status, body })
    }

    pub async fn connected(&self) -> Result<Person, Box<dyn Error>> {
        let person = self.person().await?;
        let answer = self
            .send(
                &person,
                Method::PUT,
                "/account",
                Some(&json!({ "username": crate::fake::USER, "key": crate::fake::KEY })),
            )
            .await?;
        expect(&answer, StatusCode::OK)?;
        Ok(person)
    }

    pub async fn run_job(&self, kind: &str, payload: Value) -> TestResult {
        let handler = self
            .plugin
            .jobs()
            .into_iter()
            .find(|handler| handler.kind() == kind)
            .ok_or_else(|| format!("no job handler for {kind}"))?;
        handler.run(payload, self.state.clone()).await?;
        Ok(())
    }

    pub async fn secrets(&self) -> Result<SealedSecrets, Box<dyn Error>> {
        Ok(SealedSecrets::open(self.pool().clone(), &self.key_file).await?)
    }
}

pub fn text(value: &Value) -> Result<String, Box<dyn Error>> {
    Ok(value
        .as_str()
        .ok_or_else(|| format!("{value} is not text"))?
        .to_owned())
}

pub fn expect(answer: &Answer, status: StatusCode) -> TestResult {
    if answer.status == status {
        Ok(())
    } else {
        Err(format!("expected {status}, got {}: {}", answer.status, answer.body).into())
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0_u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let le16 = |value: usize| u16::try_from(value).unwrap_or(u16::MAX).to_le_bytes();
    let le32 = |value: usize| u32::try_from(value).unwrap_or(u32::MAX).to_le_bytes();
    let mut out = Vec::new();
    let mut directory = Vec::new();
    for (name, content) in files {
        let local = le32(out.len());
        let crc = crc32(content).to_le_bytes();
        out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        out.extend_from_slice(&le16(20));
        out.extend_from_slice(&[0; 8]);
        out.extend_from_slice(&crc);
        out.extend_from_slice(&le32(content.len()));
        out.extend_from_slice(&le32(content.len()));
        out.extend_from_slice(&le16(name.len()));
        out.extend_from_slice(&le16(0));
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(content);
        directory.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        directory.extend_from_slice(&le16(20));
        directory.extend_from_slice(&le16(20));
        directory.extend_from_slice(&[0; 8]);
        directory.extend_from_slice(&crc);
        directory.extend_from_slice(&le32(content.len()));
        directory.extend_from_slice(&le32(content.len()));
        directory.extend_from_slice(&le16(name.len()));
        directory.extend_from_slice(&[0; 12]);
        directory.extend_from_slice(&local);
        directory.extend_from_slice(name.as_bytes());
    }
    let offset = le32(out.len());
    out.extend_from_slice(&directory);
    out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&le16(files.len()));
    out.extend_from_slice(&le16(files.len()));
    out.extend_from_slice(&le32(directory.len()));
    out.extend_from_slice(&offset);
    out.extend_from_slice(&le16(0));
    out
}

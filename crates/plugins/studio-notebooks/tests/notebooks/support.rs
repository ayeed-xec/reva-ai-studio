use std::error::Error;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use axum::{Extension, Router};
use serde_json::Value;
use studio_auth::http::{AuthState, SignInMethod};
use studio_db::TestDb;
use studio_notebooks::{
    ClassGpu, GpuShare, HubConnection, LabBrief, LabCode, LabNotebook, LabPlan, Notebooks, OPEN,
    RunsOn, StockedShelf,
};
use studio_observability::Metrics;
use studio_plugin::{
    Caller, EventBus, JobHandler, Permission, Plugin, PluginState, SystemClock, UserId,
};
use studio_ports::blobs::{BlobKey, BlobStore};
use studio_ports::datasets::DatasetSlug;
use studio_ports::fakes::{
    CollectingNotifier, InMemoryBlobStore, InMemoryDatasets, InMemoryLabAccess, InMemoryNotebooks,
    InMemoryRoster, InMemorySubmissions, InMemoryWorkProgress, RecordedMetrics, ScriptedInference,
};
use studio_ports::inference::{ModelId, Tier};
use studio_ports::notebooks::HubUserName;
use studio_ports::seats::Seats;
use studio_server::adapters::Ports;
use studio_server::live::Clients;
use studio_server::registry::{Registry, compiled_in};
use studio_server::{HostState, router};
use tokio::net::TcpListener;
use tower::ServiceExt;
use url::Url;
use uuid::Uuid;

pub type Failure = Box<dyn Error + Send + Sync>;
pub type TestResult = Result<(), Failure>;

pub const YEAR_ONE: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0001);
pub const TRANSFORMERS: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0002);
pub const CHOICE: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0003);
pub const YEAR_ONE_GRADING: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0021);
pub const BATCH: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0031);
pub const OTHER_BATCH: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0032);
pub const SERVER_NOTEBOOK: &str = "finetune.ipynb";
pub const MODEL: &str = "class-model";
pub const NOTEBOOK_HOST: &str = "notebooks.test";
pub const MAINTENANCE: &str = "ai4i-2020-maintenance";

pub struct Studio {
    pub app: Router,
    pub hub: Arc<InMemoryNotebooks>,
    pub datasets: Arc<InMemoryDatasets>,
    pub roster: Arc<InMemoryRoster>,
    pub files: Arc<InMemoryBlobStore>,
    pub student: Caller,
    pub browser: PathBuf,
    pub state: PluginState,
    pub jobs: Vec<JobHandler>,
    pub database: TestDb,
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: axum::http::HeaderMap,
    pub text: String,
}

impl Reply {
    pub fn json(&self) -> Result<Value, serde_json::Error> {
        serde_json::from_str(&self.text)
    }
}

pub fn year_one_files() -> Result<BlobKey, Failure> {
    Ok(BlobKey::new(format!("labs/{YEAR_ONE}/v1"))?)
}

fn open_labs() -> InMemoryLabAccess {
    let labs = InMemoryLabAccess::new();
    labs.open_to_everyone("y1-numpy", YEAR_ONE);
    labs.open_to_everyone("g31", TRANSFORMERS);
    labs.open_to_everyone("another-lab", Uuid::nil());
    labs.open_to_everyone("c01", CHOICE);
    labs
}

fn shelf() -> Result<StockedShelf, Failure> {
    Ok(StockedShelf::new([
        (
            YEAR_ONE,
            LabNotebook {
                code: LabCode::new("y1-numpy")?,
                title: "Arrays with NumPy".to_owned(),
                runs_on: RunsOn::Browser,
                files: year_one_files()?,
                grading_assignment: Some(YEAR_ONE_GRADING),
                datasets: vec![DatasetSlug::new(MAINTENANCE)?],
                brief: LabBrief::default(),
            },
        ),
        (
            TRANSFORMERS,
            LabNotebook {
                code: LabCode::new("g31")?,
                title: "Fine-tuning a small transformer".to_owned(),
                runs_on: RunsOn::Server {
                    memory_mib: NonZeroU32::try_from(2048)?,
                },
                files: transformers_files()?,
                grading_assignment: None,
                datasets: Vec::new(),
                brief: LabBrief::default(),
            },
        ),
        (
            CHOICE,
            LabNotebook {
                code: LabCode::new("c01")?,
                title: "Predict industrial equipment failures".to_owned(),
                runs_on: RunsOn::Either {
                    memory_mib: NonZeroU32::try_from(4096)?,
                },
                files: choice_files()?,
                grading_assignment: None,
                datasets: Vec::new(),
                brief: LabBrief {
                    objective: Some("Predict which machines fail next week.".to_owned()),
                    steps: vec![
                        "Load the sensor readings.".to_owned(),
                        "Train a classifier.".to_owned(),
                    ],
                },
            },
        ),
    ])
    .taken_by(YEAR_ONE, [BATCH])
    .taken_by(CHOICE, [BATCH])
    .with_gpu(ClassGpu {
        shares: vec![GpuShare {
            name: "mig-3g.48gb".to_owned(),
            size_gb: 48,
            free: true,
        }],
    }))
}

pub fn choice_files() -> Result<BlobKey, Failure> {
    Ok(BlobKey::new(format!("labs/{CHOICE}/v1"))?)
}

pub fn transformers_files() -> Result<BlobKey, Failure> {
    Ok(BlobKey::new(format!("labs/{TRANSFORMERS}/v2"))?)
}

pub const LAB_PAGE: &str = r#"<title>lab</title><script id="jupyter-config-data" type="application/json">{}</script><script>boot()</script><script src="bootstrap.js"></script>"#;

pub async fn studio(hub_url: Option<Url>, installed: bool) -> Result<Studio, Failure> {
    studio_with(hub_url, installed, Vec::new()).await
}

async fn seed_files(files: &InMemoryBlobStore) -> Result<(), Failure> {
    let folder = year_one_files()?;
    files
        .put(&folder.join("intro.ipynb")?, br#"{"cells": []}"#.to_vec())
        .await?;
    files
        .put(&folder.join("marks.csv")?, b"name,mark\nasha,9\n".to_vec())
        .await?;
    files
        .put(
            &folder.join("checks.py")?,
            b"def check_mark():\n    assert mark\n".to_vec(),
        )
        .await?;
    files
        .put(
            &folder.join("solution.ipynb")?,
            br#"{"cells": ["answer"]}"#.to_vec(),
        )
        .await?;
    files
        .put(
            &transformers_files()?.join(SERVER_NOTEBOOK)?,
            br#"{"cells": []}"#.to_vec(),
        )
        .await?;
    files
        .put(
            &choice_files()?.join("notebook.ipynb")?,
            br#"{"cells": []}"#.to_vec(),
        )
        .await?;
    Ok(())
}

pub async fn studio_with(
    hub_url: Option<Url>,
    installed: bool,
    extra: Vec<Box<dyn Plugin>>,
) -> Result<Studio, Failure> {
    studio_seated(hub_url, installed, extra, None, None).await
}

pub async fn studio_seated(
    hub_url: Option<Url>,
    installed: bool,
    extra: Vec<Box<dyn Plugin>>,
    seats: Option<Arc<dyn Seats>>,
    plan: Option<(Uuid, LabPlan)>,
) -> Result<Studio, Failure> {
    let database = TestDb::new().await?;
    let files = Arc::new(InMemoryBlobStore::new());
    seed_files(&files).await?;
    let browser = std::env::temp_dir().join(format!("reva-lite-{}", Uuid::now_v7()));
    std::fs::create_dir_all(browser.join("lab"))?;
    if installed {
        std::fs::write(
            browser.join("jupyter-lite.json"),
            r#"{"jupyter-config-data": {"appName": "JupyterLite"}}"#,
        )?;
        std::fs::write(browser.join("lab/index.html"), LAB_PAGE)?;
    }
    let hub = Arc::new(InMemoryNotebooks::new());
    let datasets = Arc::new(InMemoryDatasets::new());
    let origin = Url::parse(&format!("http://{NOTEBOOK_HOST}/"))?;
    let roster = Arc::new(InMemoryRoster::new());
    let mut stocked = shelf()?;
    if let Some((lab, plan)) = plan {
        stocked = stocked.planned(lab, plan);
    }
    let notebooks = Notebooks::new(
        Arc::new(stocked),
        files.clone(),
        roster.clone(),
        browser.clone(),
        hub_url.map(|url| HubConnection {
            runtime: hub.clone(),
            url,
            origin,
        }),
        datasets.clone(),
    )?;
    let notebooks = match seats {
        Some(seats) => notebooks.seating_with(seats),
        None => notebooks,
    };
    let student = Caller::new(
        UserId::from_uuid(Uuid::now_v7()),
        [OPEN, Permission::new("gateway.use")],
    );
    signed_up(&database, student.user(), "Asha Rao").await?;
    let live = Clients::of(
        Arc::new(
            ScriptedInference::new()
                .with_chat_model(Tier::Student, ModelId::new(MODEL)?)
                .with_reply(["Hello", " from the class model."]),
        ),
        Arc::new(RecordedMetrics::new()),
    );
    let ports = Ports {
        inference: Arc::new(live.inference.clone()),
        metrics: Arc::new(live.metrics.clone()),
        blobs: files.clone(),
        notifier: Arc::new(CollectingNotifier::new()),
        teams_channels: Vec::new(),
        mail_ready: false,
        roster: roster.clone(),
        labs: Arc::new(open_labs()),
        submissions: Arc::new(InMemorySubmissions::new()),
        work: Arc::new(InMemoryWorkProgress::new()),
        pool: database.db().pool().clone(),
        placement: None,
        shares: Vec::new(),
        gpu_import: studio_server::adapters::GpuImportSource::in_cluster(),
        live,
        studio_url: None,
    };
    let mut plugins = compiled_in(&ports, Vec::new())?;
    plugins.push(Box::new(notebooks));
    plugins.extend(extra);
    let registry = Registry::new(plugins)?;
    let state = PluginState::new(
        database.db().clone(),
        EventBus::new(registry.subscriptions()),
        Arc::new(SystemClock),
    );
    let app = router::build(
        &registry,
        HostState::new(state.clone(), Arc::new(Metrics::new()?), &registry),
        AuthState::new(database.db().pool().clone(), SignInMethod::Local),
        None,
    );
    Ok(Studio {
        app,
        hub,
        datasets,
        roster,
        files,
        student,
        browser,
        state,
        jobs: registry.jobs(),
        database,
    })
}

async fn signed_up(database: &TestDb, user: UserId, name: &str) -> Result<(), Failure> {
    sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, $2)")
        .bind(user.as_uuid())
        .bind(name)
        .execute(database.db().pool())
        .await?;
    Ok(())
}

impl Drop for Studio {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.browser);
    }
}

impl Studio {
    pub fn hub_user(&self) -> Result<HubUserName, Failure> {
        Ok(HubUserName::new(self.student.user().as_uuid().to_string())?)
    }

    pub async fn person(
        &self,
        name: &str,
        permissions: impl IntoIterator<Item = Permission>,
    ) -> Result<Caller, Failure> {
        let caller = Caller::new(UserId::from_uuid(Uuid::now_v7()), permissions);
        signed_up(&self.database, caller.user(), name).await?;
        Ok(caller)
    }

    pub async fn call(
        &self,
        method: Method,
        uri: &str,
        body: Option<&Value>,
    ) -> Result<Reply, Failure> {
        self.call_with(method, uri, body, &[]).await
    }

    pub async fn call_with(
        &self,
        method: Method,
        uri: &str,
        body: Option<&Value>,
        headers: &[(&str, &str)],
    ) -> Result<Reply, Failure> {
        self.send(&self.student, method, uri, body, headers).await
    }

    pub async fn call_as(
        &self,
        caller: &Caller,
        method: Method,
        uri: &str,
        body: Option<&Value>,
    ) -> Result<Reply, Failure> {
        self.send(caller, method, uri, body, &[]).await
    }

    async fn send(
        &self,
        caller: &Caller,
        method: Method,
        uri: &str,
        body: Option<&Value>,
        headers: &[(&str, &str)],
    ) -> Result<Reply, Failure> {
        let mut builder = Request::builder()
            .method(method)
            .uri(uri)
            .extension(caller.clone());
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = match body {
            Some(body) => builder
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(body)?))?,
            None => builder.body(Body::empty())?,
        };
        let response = self.app.clone().oneshot(request).await?;
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await?;
        Ok(Reply {
            status,
            headers,
            text: String::from_utf8_lossy(&bytes).into_owned(),
        })
    }

    pub async fn serve(&self) -> Result<String, Failure> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let app = self.app.clone().layer(Extension(self.student.clone()));
        tokio::spawn(async move { axum::serve(listener, app).await });
        Ok(format!("127.0.0.1:{}", address.port()))
    }
}

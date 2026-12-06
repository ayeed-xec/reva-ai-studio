use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::{Method, StatusCode, header};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use sqlx::PgPool;
use studio_auth::sealed::SealedSecrets;
use studio_auth::secret::{SecretSource, SecretString};
use studio_compute::fakes::InMemoryCompute;
use studio_compute::labels::Labels;
use studio_compute::names::{Namespace, WorkloadName};
use studio_compute::workload::{Workload, WorkloadPhase};
use studio_datasets::{
    Datasets, DatasetsConfig, EntraApp, Intake, Library, OVERSEE, OneDriveAccess, PUBLISH,
    STORE_MORE, Settings, SyncAccess, USE,
};
use studio_db::TestDb;
use studio_plugin::events::NotificationRequested;
use studio_plugin::{
    Caller, Clock, EventBus, ManualClock, Permission, Plugin, PluginState, Subscription, UserId,
};
use studio_ports::fakes::InMemoryRoster;
use studio_ports::roster::{BatchId, PersonId, RosterEntry};
use time::OffsetDateTime;
use tower::ServiceExt;
use url::Url;
use uuid::Uuid;

pub type TestResult = Result<(), Box<dyn Error>>;

pub const GIB: i64 = 1_024 * 1_024 * 1_024;
const MONDAY_NINE_AM: i64 = 1_796_115_600;
pub const REDIRECT: &str = "https://studio.example.edu/api/datasets/onedrive/callback";
pub const NAMESPACE: &str = "reva-finetune";
const SYNC_KIND: &str = "datasets.sync";

pub struct Studio {
    pub roster: Arc<InMemoryRoster>,
    pub compute: Arc<InMemoryCompute>,
    pub clock: Arc<ManualClock>,
    pub plugin: Arc<Datasets>,
    pub library: Library,
    pub intake: Intake,
    pub state: PluginState,
    pub root: PathBuf,
    pub key_file: PathBuf,
    told: Arc<Mutex<Vec<NotificationRequested>>>,
    scratch: PathBuf,
    app: Router,
    database: TestDb,
}

pub struct Person {
    pub caller: Caller,
    pub id: Uuid,
}

pub struct Answer {
    pub status: StatusCode,
    pub body: Value,
    pub location: Option<String>,
}

pub enum OneDrive<'a> {
    Off,
    WithoutEntra(&'a str),
    On(&'a str),
}

impl Drop for Studio {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

pub async fn studio() -> Result<Studio, Box<dyn Error>> {
    studio_with(OneDrive::Off).await
}

pub async fn studio_with(onedrive: OneDrive<'_>) -> Result<Studio, Box<dyn Error>> {
    studio_configured(onedrive, "").await
}

pub async fn studio_configured(
    onedrive: OneDrive<'_>,
    extra: &str,
) -> Result<Studio, Box<dyn Error>> {
    let database = TestDb::new().await?;
    let scratch = std::env::temp_dir().join(format!("datasets-{}", Uuid::now_v7().simple()));
    let root = scratch.join("library");
    std::fs::create_dir_all(&root)?;
    let key_file = scratch.join("secrets.key");
    let section = match onedrive {
        OneDrive::Off => String::new(),
        OneDrive::WithoutEntra(base) | OneDrive::On(base) => {
            format!("[onedrive]\nlogin_url = \"{base}/\"\ngraph_url = \"{base}/v1.0\"\n")
        }
    };
    let config = format!(
        "root = {root:?}\nclaim = \"studio-datasets\"\nstudent_quota_gib = 1\nresearcher_quota_gib = 2\nmax_file_gib = 10\n{extra}{section}",
        root = root.display().to_string()
    );
    let config: DatasetsConfig = toml::from_str(&config)?;
    let settings = Settings::try_from(config)?;
    let secrets: Arc<dyn SecretSource> =
        Arc::new(SealedSecrets::open(database.db().pool().clone(), &key_file).await?);
    let access = match onedrive {
        OneDrive::On(_) => Some(OneDriveAccess {
            app: EntraApp {
                tenant: "tenant-1".to_owned(),
                client_id: "studio-app".to_owned(),
                client_secret: SecretString::new("fixture-secret"),
            },
            redirect: Url::parse(REDIRECT)?,
            secrets,
        }),
        _ => None,
    };
    let roster = Arc::new(InMemoryRoster::new());
    let library = Library::new(database.db().pool().clone(), &settings, roster.clone());
    let clock = Arc::new(ManualClock::starting_at(
        OffsetDateTime::from_unix_timestamp(MONDAY_NINE_AM)?,
    ));
    let shared_clock: Arc<dyn Clock> = clock.clone();
    let intake = Intake::new(
        database.db().pool().clone(),
        &settings,
        shared_clock.clone(),
    );
    let compute = Arc::new(InMemoryCompute::new([Namespace::new(NAMESPACE)?]));
    let plugin = Arc::new(Datasets::new(settings, roster.clone(), access)?.with_sync(
        SyncAccess {
            compute: compute.clone(),
            public_url: Url::parse("https://studio.example.edu")?,
        },
    )?);
    let told: Arc<Mutex<Vec<NotificationRequested>>> = Arc::default();
    let state = PluginState::new(
        database.db().clone(),
        EventBus::new([listening(Arc::clone(&told))]),
        shared_clock,
    );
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
    let app = Router::new().nest("/api/datasets", routes.with_state(state.clone()));
    Ok(Studio {
        roster,
        compute,
        clock,
        plugin,
        library,
        intake,
        state,
        root,
        key_file,
        told,
        scratch,
        app,
        database,
    })
}

fn listening(told: Arc<Mutex<Vec<NotificationRequested>>>) -> Subscription {
    Subscription::new(
        "tests.record_notifications",
        move |request: NotificationRequested, _state: PluginState| {
            let told = Arc::clone(&told);
            async move {
                told.lock()
                    .map_err(|error| error.to_string())?
                    .push(request);
                Ok::<(), String>(())
            }
        },
    )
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

pub fn shared(name: &str) -> Value {
    json!({
        "name": name,
        "description": "Marks from the practice quiz.",
        "source": "Collected in class",
        "licence": "CC BY 4.0",
        "kind": "shared",
        "personal_data": false
    })
}

pub fn private(name: &str) -> Value {
    json!({ "name": name, "kind": "private" })
}

impl Studio {
    pub async fn told(&self) -> Result<Vec<NotificationRequested>, Box<dyn Error>> {
        for _ in 0..50 {
            if !self
                .told
                .lock()
                .map_err(|error| error.to_string())?
                .is_empty()
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        Ok(self.told.lock().map_err(|error| error.to_string())?.clone())
    }

    pub fn pool(&self) -> &PgPool {
        self.database.db().pool()
    }

    pub async fn student(&self) -> Result<Person, Box<dyn Error>> {
        self.person("student", &[USE]).await
    }

    pub async fn researcher(&self) -> Result<Person, Box<dyn Error>> {
        self.person("researcher", &[USE, STORE_MORE]).await
    }

    pub async fn faculty(&self) -> Result<Person, Box<dyn Error>> {
        self.person("faculty", &[USE, STORE_MORE, PUBLISH]).await
    }

    pub async fn admin(&self) -> Result<Person, Box<dyn Error>> {
        self.person("admin", &[USE, STORE_MORE, PUBLISH, OVERSEE])
            .await
    }

    pub async fn person(
        &self,
        persona: &str,
        permissions: &[Permission],
    ) -> Result<Person, Box<dyn Error>> {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, $2)")
            .bind(id)
            .bind(format!("Fixture {persona}"))
            .execute(self.pool())
            .await?;
        Ok(Person {
            caller: Caller::new(UserId::from_uuid(id), permissions.iter().copied()),
            id,
        })
    }

    pub fn enrol(&self, batch: Uuid, person: &Person) {
        self.roster.enrol(
            BatchId::from_uuid(batch),
            RosterEntry {
                roll_number: person.id.simple().to_string(),
                display_name: "Fixture student".to_owned(),
                email: format!("{}@example.edu", person.id.simple()),
                person: Some(PersonId::from_uuid(person.id)),
            },
        );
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
            .uri(format!("/api/datasets{path}"))
            .extension(person.caller.clone());
        let request = match body {
            Some(body) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(body)?))?,
            None => builder.body(Body::empty())?,
        };
        self.answer(request).await
    }

    pub async fn put_file(
        &self,
        person: &Person,
        upload: &str,
        name: &str,
        content: &[u8],
    ) -> Result<Answer, Box<dyn Error>> {
        let request = Request::builder()
            .method(Method::PUT)
            .uri(format!("/api/datasets/uploads/{upload}/files/{name}"))
            .extension(person.caller.clone())
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .header(header::CONTENT_LENGTH, content.len())
            .body(Body::from(content.to_vec()))?;
        self.answer(request).await
    }

    pub async fn raw(&self, person: &Person, path: &str) -> Result<Response, Box<dyn Error>> {
        let request = Request::builder()
            .method(Method::GET)
            .uri(format!("/api/datasets{path}"))
            .extension(person.caller.clone())
            .body(Body::empty())?;
        Ok(self.app.clone().oneshot(request).await?)
    }

    pub async fn fetch_copy(
        &self,
        person: &Person,
        token: &str,
    ) -> Result<Response, Box<dyn Error>> {
        let request = Request::builder()
            .method(Method::GET)
            .uri("/api/datasets/sync/files")
            .extension(person.caller.clone())
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())?;
        Ok(self.app.clone().oneshot(request).await?)
    }

    async fn answer(&self, request: Request) -> Result<Answer, Box<dyn Error>> {
        let response = self.app.clone().oneshot(request).await?;
        let status = response.status();
        let location = response
            .headers()
            .get(header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(ToOwned::to_owned);
        let bytes = to_bytes(response.into_body(), usize::MAX).await?;
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)?
        };
        Ok(Answer {
            status,
            body,
            location,
        })
    }

    pub async fn upload(
        &self,
        person: &Person,
        files: &[(&str, &[u8])],
    ) -> Result<String, Box<dyn Error>> {
        let started = self.send(person, Method::POST, "/uploads", None).await?;
        expect(&started, StatusCode::CREATED)?;
        let upload = text(&started.body["id"])?;
        for (name, content) in files {
            expect(
                &self.put_file(person, &upload, name, content).await?,
                StatusCode::CREATED,
            )?;
        }
        Ok(upload)
    }

    pub async fn add(
        &self,
        person: &Person,
        files: &[(&str, &[u8])],
        details: &Value,
    ) -> Result<Answer, Box<dyn Error>> {
        let upload = self.upload(person, files).await?;
        let mut body = details.clone();
        body["upload_id"] = Value::String(upload);
        self.send(person, Method::POST, "/datasets", Some(&body))
            .await
    }

    pub async fn added(
        &self,
        person: &Person,
        files: &[(&str, &[u8])],
        details: &Value,
    ) -> Result<(String, String), Box<dyn Error>> {
        let answer = self.add(person, files, details).await?;
        expect(&answer, StatusCode::CREATED)?;
        Ok((text(&answer.body["id"])?, text(&answer.body["slug"])?))
    }

    pub async fn visible_names(&self, person: &Person) -> Result<Vec<String>, Box<dyn Error>> {
        let answer = self.send(person, Method::GET, "/datasets", None).await?;
        expect(&answer, StatusCode::OK)?;
        let mut names: Vec<String> = answer.body["datasets"]
            .as_array()
            .ok_or("the list has no datasets")?
            .iter()
            .filter_map(|dataset| dataset["name"].as_str().map(ToOwned::to_owned))
            .collect();
        names.sort();
        Ok(names)
    }

    pub async fn used_space(&self, person: &Person, bytes: i64) -> TestResult {
        let dataset = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO datasets_entries (id, slug, owner_id, kind, name, description, source,
                                           personal_data, created_at, updated_at)
             VALUES ($1, $2, $3, 'private', 'Old recordings', '', '', false, now(), now())",
        )
        .bind(dataset)
        .bind(format!("old-{}", dataset.simple()))
        .bind(person.id)
        .execute(self.pool())
        .await?;
        sqlx::query(
            "INSERT INTO datasets_versions (dataset_id, version, folder, bytes, files, format,
                                            origin, added_by, created_at)
             VALUES ($1, 1, $2, $3, 1, 'files', 'upload', $4, now())",
        )
        .bind(dataset)
        .bind(format!("{dataset}/v1"))
        .bind(bytes)
        .bind(person.id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn run_jobs(&self, payload: Value) -> TestResult {
        for handler in self.plugin.jobs() {
            if handler.kind() != SYNC_KIND {
                handler.run(payload.clone(), self.state.clone()).await?;
            }
        }
        Ok(())
    }

    pub async fn sync(&self) -> TestResult {
        for handler in self.plugin.jobs() {
            if handler.kind() == SYNC_KIND {
                handler.run(json!({}), self.state.clone()).await?;
            }
        }
        Ok(())
    }

    pub async fn copy_jobs(&self) -> Result<Vec<Workload>, Box<dyn Error>> {
        use studio_compute::provider::ComputeProvider;
        let mut jobs = self
            .compute
            .list_workloads(&Namespace::new(NAMESPACE)?, &Labels::new())
            .await?;
        jobs.sort_by(|left, right| left.spec.name.cmp(&right.spec.name));
        Ok(jobs)
    }

    pub async fn finish_copies(&self, phase: &WorkloadPhase) -> Result<usize, Box<dyn Error>> {
        let namespace = Namespace::new(NAMESPACE)?;
        let jobs = self.copy_jobs().await?;
        for job in &jobs {
            self.compute
                .set_phase(&namespace, &job.spec.name, phase.clone());
        }
        Ok(jobs.len())
    }

    pub async fn copied(&self) -> TestResult {
        self.sync().await?;
        self.finish_copies(&WorkloadPhase::Succeeded).await?;
        self.sync().await
    }

    pub fn finish_copy(&self, name: &WorkloadName, phase: WorkloadPhase) -> bool {
        Namespace::new(NAMESPACE)
            .is_ok_and(|namespace| self.compute.set_phase(&namespace, name, phase))
    }

    pub async fn copies(&self) -> Result<Vec<(String, String, String, String)>, Box<dyn Error>> {
        Ok(sqlx::query_as(
            "SELECT target, path, want, state FROM datasets_syncs ORDER BY target, path",
        )
        .fetch_all(self.pool())
        .await?)
    }

    pub async fn secrets(&self) -> Result<SealedSecrets, Box<dyn Error>> {
        Ok(SealedSecrets::open(self.pool().clone(), &self.key_file).await?)
    }

    pub fn file(&self, dataset: &str, version: u32, path: &str) -> PathBuf {
        self.root
            .join(dataset)
            .join(format!("v{version}"))
            .join(Path::new(path))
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
        Err(format!(
            "expected {status}, the studio answered {}: {}",
            answer.status, answer.body
        )
        .into())
    }
}

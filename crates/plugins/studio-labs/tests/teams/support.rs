use std::error::Error;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use studio_auth::http::{AuthState, LOCAL_SIGN_IN_PATH, SignInMethod};
use studio_auth::local::NewLocalAccount;
use studio_auth::persona::Persona;
use studio_auth::roles::{self, Actor, NewAssignment};
use studio_auth::secret::SecretString;
use studio_auth::service;
use studio_auth::user::UserId as AccountId;
use studio_db::TestDb;
use studio_labs::{Labs, PUBLISH};
use studio_observability::Metrics;
use studio_plugin::events::teaching::LabPublished;
use studio_plugin::{
    Caller, Clock, EventBus, ManualClock, Permission, PluginState, Scope, Subscription, UserId,
};
use studio_ports::fakes::{
    InMemoryBlobStore, InMemoryDatasets, InMemoryModelUse, InMemoryRoster, InMemorySubmissions,
    InMemoryWorkProgress, ScriptedGradingRunner, ScriptedInference, ScriptedRun,
};
use studio_ports::grading::{CheckResult, GradingOutcome, GradingRun};
use studio_ports::inference::{ModelId, Tier};
use studio_ports::roster::{BatchId, PersonId, RosterEntry};
use studio_server::planning::PlannerSeats;
use studio_server::registry::Registry;
use studio_server::runner::JobRunner;
use studio_server::{HostState, router};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;
use uuid::Uuid;

pub type TestResult = Result<(), Box<dyn Error>>;

const MONDAY_NINE_AM: i64 = 1_799_040_600;
const PASSWORD: &str = "fixture password for every persona";
pub const MEASURED_MEMORY_MB: u32 = 9_000;
pub const DRAFT_REPLY: &str = "Here is a draft.\n```python\naccuracy = 0.97\n```\n```python\ndef check_accuracy(points=2):\n    assert True\n```\n";

pub struct Host {
    app: Router,
    pub clock: Arc<ManualClock>,
    pub roster: Arc<InMemoryRoster>,
    pub work: Arc<InMemoryWorkProgress>,
    pub model: Arc<InMemoryModelUse>,
    pub announced: Arc<Mutex<Vec<LabPublished>>>,
    pub files: Arc<InMemoryBlobStore>,
    pub graded: Arc<Mutex<Vec<GradingRun>>>,
    pub datasets: Arc<InMemoryDatasets>,
    pub submissions: Arc<InMemorySubmissions>,
    jobs: JobRunner,
    registry: Registry,
    database: TestDb,
}

pub struct Session {
    pub id: Uuid,
    cookie: String,
}

pub struct Answer {
    pub status: StatusCode,
    pub body: Value,
}

impl Answer {
    pub fn text(&self, field: &str) -> String {
        self.body[field].as_str().unwrap_or_default().to_owned()
    }
}

impl Host {
    pub async fn start() -> Result<Self, Box<dyn Error>> {
        let database = TestDb::new().await?;
        let roster = Arc::new(InMemoryRoster::new());
        let work = Arc::new(InMemoryWorkProgress::new());
        let model = Arc::new(InMemoryModelUse::new(NonZeroU32::MIN));
        let files = Arc::new(InMemoryBlobStore::new());
        let graded = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&graded);
        let scripted = ScriptedGradingRunner::new(move |run: &GradingRun| {
            seen.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(run.clone());
            grade(run)
        })
        .reporting_peak_memory_mb(MEASURED_MEMORY_MB);
        let drafting = ScriptedInference::new()
            .with_chat_model(Tier::Researcher, ModelId::new("fixture-chat")?)
            .with_reply([DRAFT_REPLY]);
        let datasets = Arc::new(InMemoryDatasets::new());
        let submissions = Arc::new(InMemorySubmissions::new());
        let registry = Registry::new(vec![Box::new(
            Labs::new(
                files.clone(),
                roster.clone(),
                submissions.clone(),
                work.clone(),
                model.clone(),
            )
            .grading_trials_with(Some(Arc::new(scripted)))
            .drafting_with(Arc::new(drafting))
            .planning_seats_with(Arc::new(PlannerSeats::new(database.db().pool().clone())))
            .importing_datasets_with(datasets.clone()),
        )])?;
        let clock = Arc::new(ManualClock::starting_at(
            OffsetDateTime::from_unix_timestamp(MONDAY_NINE_AM)?,
        ));
        let shared_clock: Arc<dyn Clock> = clock.clone();
        let announced = Arc::new(Mutex::new(Vec::new()));
        let recorder = Arc::clone(&announced);
        let listening = Subscription::new(
            "labs.record_publications",
            move |published: LabPublished, _state| {
                let recorder = Arc::clone(&recorder);
                async move {
                    recorder
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(published);
                    Ok::<(), std::convert::Infallible>(())
                }
            },
        );
        let state = PluginState::new(
            database.db().clone(),
            EventBus::new(registry.subscriptions().into_iter().chain([listening])),
            shared_clock,
        );
        let metrics = Arc::new(Metrics::new()?);
        let jobs = JobRunner::new(state.clone(), Arc::clone(&metrics), registry.jobs());
        let app = router::build(
            &registry,
            HostState::new(state, metrics, &registry),
            AuthState::new(database.db().pool().clone(), SignInMethod::Local),
            None,
        );
        service::create_local_account(
            database.db().pool(),
            NewLocalAccount {
                username: "studio.admin".to_owned(),
                password: SecretString::new(PASSWORD),
                display_name: "Studio Admin".to_owned(),
                persona: Persona::Admin,
            },
            clock.now(),
        )
        .await?;
        Ok(Self {
            app,
            clock,
            roster,
            work,
            model,
            announced,
            files,
            graded,
            datasets,
            submissions,
            jobs,
            registry,
            database,
        })
    }

    pub async fn run_jobs(&self) -> TestResult {
        while self.jobs.tick().await?.is_some() {}
        Ok(())
    }

    pub fn pool(&self) -> &PgPool {
        self.database.db().pool()
    }

    pub fn at(&self, days: i64) -> Result<String, Box<dyn Error>> {
        Ok((self.clock.now() + Duration::days(days)).format(&Rfc3339)?)
    }

    pub async fn sign_in(
        &self,
        persona: Persona,
        display_name: &str,
    ) -> Result<Session, Box<dyn Error>> {
        let username = display_name.to_lowercase().replace(' ', ".");
        let id = service::create_local_account(
            self.pool(),
            NewLocalAccount {
                username: username.clone(),
                password: SecretString::new(PASSWORD),
                display_name: display_name.to_owned(),
                persona,
            },
            self.clock.now(),
        )
        .await?;
        let response = self
            .app
            .clone()
            .oneshot(
                Request::post(LOCAL_SIGN_IN_PATH)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(serde_json::to_vec(
                        &json!({ "username": username, "password": PASSWORD }),
                    )?))?,
            )
            .await?;
        let cookie = response
            .headers()
            .get(header::SET_COOKIE)
            .ok_or("signing in set no cookie")?
            .to_str()?
            .split(';')
            .next()
            .ok_or("the session cookie is empty")?
            .to_owned();
        Ok(Session {
            id: id.as_uuid(),
            cookie,
        })
    }

    pub async fn send(
        &self,
        session: &Session,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> Result<Answer, Box<dyn Error>> {
        let builder = Request::builder()
            .method(method)
            .uri(format!("/api/labs{uri}"))
            .header(header::COOKIE, &session.cookie);
        let request = match body {
            Some(body) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&body)?))?,
            None => builder.body(Body::empty())?,
        };
        self.answer(request).await
    }

    async fn answer(&self, request: Request<Body>) -> Result<Answer, Box<dyn Error>> {
        let response = self.app.clone().oneshot(request).await?;
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await?;
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)?
        };
        Ok(Answer { status, body })
    }

    pub async fn upload(
        &self,
        session: &Session,
        uri: &str,
        bytes: &[u8],
    ) -> Result<Answer, Box<dyn Error>> {
        let request = Request::builder()
            .method(Method::PUT)
            .uri(format!("/api/labs{uri}"))
            .header(header::COOKIE, &session.cookie)
            .body(Body::from(bytes.to_vec()))?;
        self.answer(request).await
    }

    pub async fn post_bytes(
        &self,
        session: &Session,
        uri: &str,
        bytes: Vec<u8>,
    ) -> Result<Answer, Box<dyn Error>> {
        let request = Request::builder()
            .method(Method::POST)
            .uri(format!("/api/labs{uri}"))
            .header(header::COOKIE, &session.cookie)
            .header(header::CONTENT_TYPE, "application/zip")
            .body(Body::from(bytes))?;
        self.answer(request).await
    }

    pub async fn raw(
        &self,
        session: &Session,
        uri: &str,
    ) -> Result<(StatusCode, Vec<u8>), Box<dyn Error>> {
        let request = Request::builder()
            .uri(format!("/api/labs{uri}"))
            .header(header::COOKIE, &session.cookie)
            .body(Body::empty())?;
        let response = self.app.clone().oneshot(request).await?;
        let status = response.status();
        Ok((
            status,
            to_bytes(response.into_body(), usize::MAX).await?.to_vec(),
        ))
    }

    pub async fn create_lab(&self, author: &Session, slug: &str) -> Result<String, Box<dyn Error>> {
        let created = self
            .send(
                author,
                Method::POST,
                "/labs",
                Some(json!({
                    "slug": slug,
                    "title": format!("Lab {slug}"),
                    "manifest": {
                        "rung": "class_model",
                        "runtime": "browser",
                        "memory_mb": null,
                        "input_tokens": 512,
                        "output_tokens": 128,
                    },
                })),
            )
            .await?;
        if created.status != StatusCode::CREATED {
            return Err(format!(
                "creating {slug} answered {}: {}",
                created.status, created.body
            )
            .into());
        }
        let lab = created.text("id");
        for name in ["notebook.ipynb", "checks.py"] {
            let uploaded = self
                .upload(
                    author,
                    &format!("/labs/{lab}/versions/1/files/{name}"),
                    name.as_bytes(),
                )
                .await?;
            if uploaded.status != StatusCode::NO_CONTENT {
                return Err(format!("uploading {name} answered {}", uploaded.status).into());
            }
        }
        Ok(lab)
    }

    pub async fn add_to_team(
        &self,
        manager: &Session,
        lab: &str,
        person: &Session,
        role: &str,
    ) -> Result<Answer, Box<dyn Error>> {
        self.send(
            manager,
            Method::PUT,
            &format!("/labs/{lab}/team/{}", person.id),
            Some(json!({ "role": role })),
        )
        .await
    }

    pub async fn publish(
        &self,
        teacher: &Session,
        (lab, version): (&str, u32),
        batch: Uuid,
        opens_in_days: i64,
    ) -> Result<Answer, Box<dyn Error>> {
        self.send(
            teacher,
            Method::POST,
            &format!("/labs/{lab}/versions/{version}/assignments"),
            Some(json!({
                "cohort_id": batch,
                "class_slot_id": null,
                "opens_at": self.at(opens_in_days)?,
                "due_at": self.at(opens_in_days + 7)?,
            })),
        )
        .await
    }

    pub async fn teach_batch(&self, admin: &Session, teacher: &Session, batch: Uuid) -> TestResult {
        let catalogue = self.registry.catalogue();
        let scope = Scope::Batch(batch);
        let manager = Caller::new(UserId::from_uuid(admin.id), [Permission::ROLES_MANAGE])
            .granted_on(PUBLISH, scope);
        let role = roles::roles(self.pool())
            .await?
            .into_iter()
            .find(|role| role.key.as_str() == "batch_teacher")
            .ok_or("no batch teacher role")?;
        roles::assign(
            self.pool(),
            &Actor {
                caller: &manager,
                request_id: "fixture",
            },
            &catalogue,
            NewAssignment {
                user: AccountId::from_uuid(teacher.id),
                role: role.id,
                scope: Some(scope),
                expires_at: None,
            },
            self.clock.now(),
        )
        .await?;
        Ok(())
    }

    pub fn enrol(&self, student: &Session, batch: Uuid) {
        self.roster.enrol(
            BatchId::from_uuid(batch),
            RosterEntry {
                roll_number: format!("R{}", student.id.simple()),
                display_name: "Student".to_owned(),
                email: format!("{}@example.edu", student.id.simple()),
                person: Some(PersonId::from_uuid(student.id)),
            },
        );
    }

    pub fn announcements(&self) -> Vec<LabPublished> {
        self.announced
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

pub fn titles(answer: &Answer, list: &str, field: &str) -> Vec<String> {
    answer.body[list]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| item[field].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn grade(run: &GradingRun) -> ScriptedRun {
    let checks = String::from_utf8_lossy(&run.checks);
    let results = checks
        .lines()
        .filter_map(|line| line.strip_prefix("def check_"))
        .enumerate()
        .map(|(index, line)| {
            let name = line.split('(').next().unwrap_or_default();
            let points = line
                .split("points=")
                .nth(1)
                .and_then(|rest| rest.split(')').next())
                .and_then(|points| points.parse().ok())
                .unwrap_or(1);
            if index == 0 {
                CheckResult::passed(name, points)
            } else {
                CheckResult::failed(name, points, "accuracy was 0.42, below 0.9")
            }
        })
        .collect();
    let mut executed: Value = serde_json::from_slice(&run.notebook).unwrap_or_default();
    if let Some(cell) = executed["cells"].get_mut(0) {
        cell["outputs"] = json!([{"output_type": "stream", "name": "stdout", "text": "trained\n"}]);
    }
    ScriptedRun {
        takes: std::time::Duration::ZERO,
        outcome: GradingOutcome::Checked {
            executed: serde_json::to_vec(&executed).unwrap_or_default(),
            checks: results,
        },
    }
}

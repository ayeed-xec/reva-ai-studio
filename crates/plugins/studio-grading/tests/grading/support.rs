use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use studio_auth::http::{AuthState, LOCAL_SIGN_IN_PATH, SignInMethod};
use studio_auth::local::NewLocalAccount;
use studio_auth::persona::Persona;
use studio_auth::secret::SecretString;
use studio_auth::service;
use studio_db::TestDb;
use studio_db::jobs::{JobId, NewJob};
use studio_grading::Grading;
use studio_observability::Metrics;
use studio_plugin::events::teaching::{
    GradesReleased, LabPublished, SET_UP_GRADING_JOB, SetUpGrading,
};
use studio_plugin::{
    Clock, EventBus, ManualClock, Permission, Plugin, PluginState, Routes, Subscription, UserId,
};
use studio_ports::blobs::{BlobKey, BlobStore};
use studio_ports::fakes::{InMemoryBlobStore, InMemoryRoster, ScriptedGradingRunner, ScriptedRun};
use studio_ports::grading::{CheckResult, GradingOutcome, GradingRun};
use studio_ports::roster::{BatchId, PersonId, RosterEntry};
use studio_server::registry::Registry;
use studio_server::runner::JobRunner;
use studio_server::{HostState, router};
use time::OffsetDateTime;
use tokio::sync::{Mutex, mpsc};
use tower::ServiceExt;
use uuid::Uuid;

pub type TestResult = Result<(), Box<dyn Error>>;

const MONDAY_NINE_AM: i64 = 1_796_115_600;
const PASSWORD: &str = "fixture password for every persona";
pub const ASSIGNMENT: &str = "0193a5d2-7c4e-7a10-9f00-00000000a001";
pub const OTHER_ASSIGNMENT: &str = "0193a5d2-7c4e-7a10-9f00-00000000a002";
pub const LAB: &str = "0193a5d2-7c4e-7a10-9f00-00000000b001";
pub const BATCH: &str = "0193a5d2-7c4e-7a10-9f00-00000000c001";
pub const OTHER_BATCH: &str = "0193a5d2-7c4e-7a10-9f00-00000000c002";
pub const CHECKS: &str = "def check_trains_model(points=2):\n    assert trained\n\ndef check_reports_accuracy():\n    \"\"\"Print the accuracy on the last line.\"\"\"\n    assert accuracy\n";

pub struct Class {
    app: Router,
    pub clock: Arc<ManualClock>,
    jobs: JobRunner,
    state: PluginState,
    blobs: Arc<InMemoryBlobStore>,
    roster: Arc<InMemoryRoster>,
    released: Mutex<mpsc::UnboundedReceiver<GradesReleased>>,
    database: TestDb,
}

pub struct Person {
    pub id: Uuid,
    cookie: String,
}

pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub text: String,
}

struct Listener {
    released: mpsc::UnboundedSender<GradesReleased>,
}

impl Plugin for Listener {
    fn id(&self) -> &'static str {
        "listener"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[]
    }

    fn routes(&self) -> Routes {
        Routes::new()
    }

    fn subscriptions(&self) -> Vec<Subscription> {
        let released = self.released.clone();
        vec![Subscription::new(
            "listener.record_release",
            move |event: GradesReleased, _state| {
                let released = released.clone();
                async move { released.send(event).map_err(|error| error.to_string()) }
            },
        )]
    }
}

pub async fn class(
    script: impl Fn(&GradingRun) -> ScriptedRun + Send + Sync + 'static,
) -> Result<Class, Box<dyn Error>> {
    let database = TestDb::new().await?;
    let blobs = Arc::new(InMemoryBlobStore::new());
    let roster = Arc::new(InMemoryRoster::new());
    let grading = Grading::new(
        blobs.clone(),
        Arc::new(ScriptedGradingRunner::new(script)),
        roster.clone(),
    );
    let (sender, released) = mpsc::unbounded_channel();
    let registry = Registry::new(vec![
        Box::new(grading),
        Box::new(Listener { released: sender }),
    ])?;
    let clock = Arc::new(ManualClock::starting_at(
        OffsetDateTime::from_unix_timestamp(MONDAY_NINE_AM)?,
    ));
    let shared_clock: Arc<dyn Clock> = clock.clone();
    let state = PluginState::new(
        database.db().clone(),
        EventBus::new(registry.subscriptions()),
        shared_clock,
    );
    let metrics = Arc::new(Metrics::new()?);
    let app = router::build(
        &registry,
        HostState::new(state.clone(), Arc::clone(&metrics), &registry),
        AuthState::new(database.db().pool().clone(), SignInMethod::Local),
        None,
    );
    let jobs = JobRunner::new(state.clone(), metrics, registry.jobs());
    Ok(Class {
        app,
        clock,
        jobs,
        state,
        blobs,
        roster,
        released: Mutex::new(released),
        database,
    })
}

pub fn grader(run: &GradingRun) -> ScriptedRun {
    let notebook: Value = serde_json::from_slice(&run.notebook).unwrap_or_default();
    let cells = notebook["cells"].as_array().cloned().unwrap_or_default();
    let sources: String = cells
        .iter()
        .filter_map(|cell| cell["source"].as_str())
        .collect();
    let printed = notebook.to_string();
    let claims_full_marks = printed.contains("accuracy: 0.99");
    let check = |name: &str, points, passed| {
        if passed || claims_full_marks {
            CheckResult::passed(name, points)
        } else {
            CheckResult::failed(name, points, "AssertionError")
        }
    };
    ScriptedRun {
        takes: Duration::from_secs(if sources.contains("while True") {
            900
        } else {
            3
        }),
        outcome: GradingOutcome::Checked {
            executed: run.notebook.clone(),
            checks: vec![
                check("trains_model", 2, sources.contains("model.fit(")),
                check("reports_accuracy", 1, sources.contains("print(")),
            ],
        },
    }
}

pub fn notebook(source: &str, printed: Option<&str>) -> Value {
    let outputs = printed.map_or_else(
        || json!([]),
        |text| json!([{ "output_type": "stream", "name": "stdout", "text": text }]),
    );
    json!({
        "nbformat": 4,
        "nbformat_minor": 5,
        "metadata": {},
        "cells": [{
            "cell_type": "code",
            "id": "work",
            "metadata": {},
            "execution_count": printed.map(|_| 7),
            "outputs": outputs,
            "source": source
        }]
    })
}

pub fn setup(time_limit_seconds: u32) -> Value {
    json!({
        "lab_id": LAB,
        "title": "Lab 4 · Baseline classifier",
        "checks": CHECKS,
        "time_limit_seconds": time_limit_seconds,
        "points_possible": 3
    })
}

impl Class {
    pub fn pool(&self) -> &PgPool {
        self.database.db().pool()
    }

    pub async fn person(&self, persona: Persona, name: &str) -> Result<Person, Box<dyn Error>> {
        let username = name.to_lowercase().replace(' ', ".");
        let id = service::create_local_account(
            self.pool(),
            NewLocalAccount {
                username: username.clone(),
                password: SecretString::new(PASSWORD),
                display_name: name.to_owned(),
                persona,
            },
            self.clock.now(),
        )
        .await?
        .as_uuid();
        let signed_in = self
            .send(
                None,
                Method::POST,
                LOCAL_SIGN_IN_PATH,
                Some(&json!({ "username": username, "password": PASSWORD })),
            )
            .await?;
        let cookie = signed_in
            .headers
            .get(header::SET_COOKIE)
            .ok_or("signing in set no cookie")?
            .to_str()?
            .split(';')
            .next()
            .ok_or("the session cookie is empty")?
            .to_owned();
        Ok(Person { id, cookie })
    }

    pub async fn teacher(&self, name: &str) -> Result<Person, Box<dyn Error>> {
        let teacher = self.person(Persona::Faculty, name).await?;
        self.assign(&teacher, "batch_teacher", "batch", BATCH)
            .await?;
        Ok(teacher)
    }

    pub async fn assign(
        &self,
        person: &Person,
        role: &str,
        scope: &str,
        scope_id: &str,
    ) -> TestResult {
        sqlx::query(
            "INSERT INTO role_assignments (id, user_id, role_id, scope, scope_id, source, created_at, updated_at)
             SELECT gen_random_uuid(), $1, id, $2::role_scope, $3, 'admin', now(), now()
             FROM roles WHERE key = $4",
        )
        .bind(person.id)
        .bind(scope)
        .bind(Uuid::parse_str(scope_id)?)
        .bind(role)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn student(&self, name: &str) -> Result<Person, Box<dyn Error>> {
        self.student_of(name, BATCH).await
    }

    pub async fn student_of(&self, name: &str, batch: &str) -> Result<Person, Box<dyn Error>> {
        let student = self.person(Persona::Student, name).await?;
        self.roster.enrol(
            BatchId::from_uuid(Uuid::parse_str(batch)?),
            RosterEntry {
                roll_number: format!("R{}", student.id.simple()),
                display_name: name.to_owned(),
                email: format!("{}@reva.example", name.to_lowercase().replace(' ', ".")),
                person: Some(PersonId::from_uuid(student.id)),
            },
        );
        Ok(student)
    }

    pub fn enrol_without_account(&self, name: &str, roll_number: &str) -> TestResult {
        self.roster.enrol(
            BatchId::from_uuid(Uuid::parse_str(BATCH)?),
            RosterEntry {
                roll_number: roll_number.to_owned(),
                display_name: name.to_owned(),
                email: format!("{}@reva.example", name.to_lowercase().replace(' ', ".")),
                person: None,
            },
        );
        Ok(())
    }

    pub async fn publish(&self, assignment: &str, batch: &str, checks: &str) -> TestResult {
        let checks_key = format!("labs/baseline-classifier/{assignment}/checks.py");
        self.blobs
            .put(
                &BlobKey::new(checks_key.clone())?,
                checks.as_bytes().to_vec(),
            )
            .await?;
        let now = self.clock.now();
        self.state.publish(&LabPublished {
            assignment: Uuid::parse_str(assignment)?,
            lab: Uuid::parse_str(LAB)?,
            batch: Uuid::parse_str(batch)?,
            version: 1,
            title: "Lab 4 · Baseline classifier".to_owned(),
            checks_key,
            opens_at: now,
            due_at: now + time::Duration::days(7),
            published_by: UserId::from_uuid(Uuid::nil()),
        });
        for _ in 0..200 {
            let set_up: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM grading_assignments WHERE assignment_id = $1)",
            )
            .bind(Uuid::parse_str(assignment)?)
            .fetch_one(self.pool())
            .await?;
            if set_up {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Err("publishing the lab set up no grading".into())
    }

    pub async fn queue_set_up(&self, key: &str, checks: &str, replaces_checks: bool) -> TestResult {
        let checks_key = format!("labs/baseline-classifier/{key}/checks.py");
        self.blobs
            .put(
                &BlobKey::new(checks_key.clone())?,
                checks.as_bytes().to_vec(),
            )
            .await?;
        let now = self.clock.now();
        let payload = serde_json::to_value(SetUpGrading {
            assignment: Uuid::parse_str(ASSIGNMENT)?,
            lab: Uuid::parse_str(LAB)?,
            batch: Uuid::parse_str(BATCH)?,
            title: "Lab 4 · Baseline classifier".to_owned(),
            checks_key,
            due_at: now + time::Duration::days(7),
            replaces_checks,
        })?;
        studio_db::store::enqueue_job(
            self.pool(),
            &NewJob {
                id: JobId::generate(),
                kind: SET_UP_GRADING_JOB,
                idempotency_key: key,
                payload: &payload,
                max_attempts: std::num::NonZeroU32::MIN,
                run_at: now,
            },
        )
        .await?;
        Ok(())
    }

    pub async fn released(&self) -> Result<GradesReleased, Box<dyn Error>> {
        Ok(
            tokio::time::timeout(Duration::from_secs(2), self.released.lock().await.recv())
                .await?
                .ok_or("the listener stopped before grades were released")?,
        )
    }

    pub async fn send(
        &self,
        person: Option<&Person>,
        method: Method,
        uri: &str,
        body: Option<&Value>,
    ) -> Result<Answer, Box<dyn Error>> {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(person) = person {
            builder = builder.header(header::COOKIE, &person.cookie);
        }
        let request = match body {
            Some(body) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(body)?))?,
            None => builder.body(Body::empty())?,
        };
        let response = self.app.clone().oneshot(request).await?;
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await?;
        Ok(Answer {
            status,
            headers,
            text: String::from_utf8(bytes.to_vec())?,
        })
    }

    pub async fn set_up(&self, teacher: &Person, time_limit_seconds: u32) -> TestResult {
        self.publish(ASSIGNMENT, BATCH, CHECKS).await?;
        let answer = self
            .send(
                Some(teacher),
                Method::PUT,
                &format!("/api/grading/assignments/{ASSIGNMENT}"),
                Some(&setup(time_limit_seconds)),
            )
            .await?;
        expect(&answer, StatusCode::OK)
    }

    pub async fn submit_to(
        &self,
        student: &Person,
        assignment: &str,
        notebook: &Value,
    ) -> Result<Answer, Box<dyn Error>> {
        self.send(
            Some(student),
            Method::POST,
            &format!("/api/grading/my/assignments/{assignment}/submissions"),
            Some(notebook),
        )
        .await
    }

    pub async fn submit(
        &self,
        student: &Person,
        notebook: &Value,
    ) -> Result<String, Box<dyn Error>> {
        let answer = self.submit_to(student, ASSIGNMENT, notebook).await?;
        expect(&answer, StatusCode::ACCEPTED)?;
        Ok(answer.json()?["id"]
            .as_str()
            .ok_or("the submission answer has no id")?
            .to_owned())
    }

    pub async fn grade_everything_queued(&self) -> TestResult {
        while self.jobs.tick().await?.is_some() {}
        Ok(())
    }
}

impl Answer {
    pub fn json(&self) -> Result<Value, Box<dyn Error>> {
        Ok(serde_json::from_str(&self.text)?)
    }

    pub fn request_id(&self) -> Result<&str, Box<dyn Error>> {
        Ok(self
            .headers
            .get("x-request-id")
            .ok_or("the answer has no request id")?
            .to_str()?)
    }
}

pub fn expect(answer: &Answer, status: StatusCode) -> TestResult {
    if answer.status == status {
        Ok(())
    } else {
        Err(format!("expected {status}, got {}: {}", answer.status, answer.text).into())
    }
}

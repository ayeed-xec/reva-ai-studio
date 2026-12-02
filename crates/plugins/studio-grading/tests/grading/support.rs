use std::error::Error;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use studio_auth::http::{AuthState, LOCAL_SIGN_IN_PATH, SignInMethod};
use studio_auth::local::NewLocalAccount;
use studio_auth::persona::Persona;
use studio_auth::secret::SecretString;
use studio_auth::service;
use studio_db::TestDb;
use studio_grading::Grading;
use studio_observability::Metrics;
use studio_plugin::{Clock, EventBus, ManualClock, PluginState};
use studio_ports::fakes::{InMemoryBlobStore, ScriptedGradingRunner, ScriptedRun};
use studio_ports::grading::{CheckResult, GradingOutcome, GradingRun};
use studio_server::registry::Registry;
use studio_server::runner::JobRunner;
use studio_server::{HostState, router};
use time::OffsetDateTime;
use tower::ServiceExt;
use uuid::Uuid;

pub type TestResult = Result<(), Box<dyn Error>>;

const MONDAY_NINE_AM: i64 = 1_796_115_600;
const PASSWORD: &str = "fixture password for every persona";
pub const ASSIGNMENT: &str = "0193a5d2-7c4e-7a10-9f00-00000000a001";
pub const LAB: &str = "0193a5d2-7c4e-7a10-9f00-00000000b001";

pub struct Class {
    app: Router,
    pub clock: Arc<ManualClock>,
    jobs: JobRunner,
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

pub async fn class(
    script: impl Fn(&GradingRun) -> ScriptedRun + Send + Sync + 'static,
) -> Result<Class, Box<dyn Error>> {
    let database = TestDb::new().await?;
    let grading = Grading::new(
        Arc::new(InMemoryBlobStore::new()),
        Arc::new(ScriptedGradingRunner::new(script)),
    );
    let registry = Registry::new(vec![Box::new(grading)])?;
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
    let jobs = JobRunner::new(state, metrics, registry.jobs());
    Ok(Class {
        app,
        clock,
        jobs,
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
        "checks": "def check_trains_model(points=2):\n    assert trained\n\ndef check_reports_accuracy():\n    assert accuracy\n",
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

    pub async fn set_up(&self, faculty: &Person, time_limit_seconds: u32) -> TestResult {
        let answer = self
            .send(
                Some(faculty),
                Method::PUT,
                &format!("/api/grading/assignments/{ASSIGNMENT}"),
                Some(&setup(time_limit_seconds)),
            )
            .await?;
        expect(&answer, StatusCode::OK)
    }

    pub async fn submit(
        &self,
        student: &Person,
        notebook: &Value,
    ) -> Result<String, Box<dyn Error>> {
        let answer = self
            .send(
                Some(student),
                Method::POST,
                &format!("/api/grading/my/assignments/{ASSIGNMENT}/submissions"),
                Some(notebook),
            )
            .await?;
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

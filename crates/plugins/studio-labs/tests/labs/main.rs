mod authoring;
mod learning;
mod publishing;

use std::error::Error;
use std::num::NonZeroU32;
use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use axum::{Extension, Router};
use serde_json::{Value, json};
use studio_db::TestDb;
use studio_labs::{AUTHOR, CREATE, Labs, MANAGE_TEAM, OPEN, PUBLISH};
use studio_plugin::{Caller, Catalogue, Clock, EventBus, ManualClock, Plugin, PluginState, UserId};
use studio_ports::fakes::{
    InMemoryBlobStore, InMemoryModelUse, InMemoryRoster, InMemorySubmissions, InMemoryWorkProgress,
};
use studio_ports::roster::{BatchId, PersonId, RosterEntry};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;
use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error>>;

const MONDAY_NINE_AM: i64 = 1_799_040_600;

struct Studio {
    app: Router,
    clock: Arc<ManualClock>,
    files: Arc<InMemoryBlobStore>,
    roster: Arc<InMemoryRoster>,
    submissions: Arc<InMemorySubmissions>,
    database: TestDb,
}

struct Answer {
    status: StatusCode,
    body: Value,
}

impl Studio {
    async fn new() -> Result<Self, Box<dyn Error>> {
        let database = TestDb::new().await?;
        let clock = Arc::new(ManualClock::starting_at(
            OffsetDateTime::from_unix_timestamp(MONDAY_NINE_AM)?,
        ));
        let shared_clock: Arc<dyn Clock> = clock.clone();
        let state = PluginState::new(database.db().clone(), EventBus::new([]), shared_clock);
        let files = Arc::new(InMemoryBlobStore::new());
        let roster = Arc::new(InMemoryRoster::new());
        let submissions = Arc::new(InMemorySubmissions::new());
        let labs = Labs::new(
            files.clone(),
            roster.clone(),
            submissions.clone(),
            Arc::new(InMemoryWorkProgress::new()),
            Arc::new(InMemoryModelUse::new(NonZeroU32::MIN)),
        );
        let catalogue = Catalogue::new(
            labs.permissions().iter().copied(),
            labs.scoped_permissions().iter().copied(),
        );
        let app = labs
            .routes()
            .into_iter()
            .fold(Router::new(), |router, route| {
                router.route(route.path(), route.into_handler())
            })
            .layer(Extension(catalogue))
            .with_state(state);
        Ok(Self {
            app,
            clock,
            files,
            roster,
            submissions,
            database,
        })
    }

    fn student_of(&self, batch: &str) -> Result<Caller, Box<dyn Error>> {
        let learner = student();
        self.roster.enrol(
            BatchId::from_uuid(Uuid::parse_str(batch)?),
            RosterEntry {
                roll_number: format!("R{}", learner.user().as_uuid().simple()),
                display_name: "Diya Patel".to_owned(),
                email: format!("{}@example.edu", learner.user().as_uuid().simple()),
                person: Some(PersonId::from_uuid(learner.user().as_uuid())),
            },
        );
        Ok(learner)
    }

    fn at(&self, days: i64, hours: i64) -> Result<String, Box<dyn Error>> {
        Ok((self.clock.now() + Duration::days(days) + Duration::hours(hours)).format(&Rfc3339)?)
    }

    async fn send(
        &self,
        caller: &Caller,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> Result<Answer, Box<dyn Error>> {
        let builder = Request::builder()
            .method(method)
            .uri(uri)
            .extension(caller.clone());
        let request = match body {
            Some(body) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&body)?))?,
            None => builder.body(Body::empty())?,
        };
        self.answer(request).await
    }

    async fn upload(
        &self,
        caller: &Caller,
        uri: &str,
        bytes: &[u8],
    ) -> Result<Answer, Box<dyn Error>> {
        let request = Request::builder()
            .method(Method::PUT)
            .uri(uri)
            .extension(caller.clone())
            .body(Body::from(bytes.to_vec()))?;
        self.answer(request).await
    }

    async fn download(&self, caller: &Caller, uri: &str) -> Result<Vec<u8>, Box<dyn Error>> {
        let request = Request::builder()
            .uri(uri)
            .extension(caller.clone())
            .body(Body::empty())?;
        let response = self.app.clone().oneshot(request).await?;
        assert_eq!(response.status(), StatusCode::OK);
        Ok(to_bytes(response.into_body(), usize::MAX).await?.to_vec())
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

    async fn create_lab(
        &self,
        faculty: &Caller,
        slug: &str,
        title: &str,
        rung: &str,
    ) -> Result<String, Box<dyn Error>> {
        let created = self
            .send(
                faculty,
                Method::POST,
                "/labs",
                Some(json!({
                    "slug": slug,
                    "title": title,
                    "summary": "Fit a small network and read its confusion matrix.",
                    "manifest": manifest(rung),
                })),
            )
            .await?;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
        Ok(text(&created.body["id"]))
    }

    async fn bundle(&self, faculty: &Caller, lab: &str, version: u32) -> TestResult {
        for name in ["notebook.ipynb", "checks.py"] {
            let uploaded = self
                .upload(
                    faculty,
                    &format!("/labs/{lab}/versions/{version}/files/{name}"),
                    format!("{name} of version {version}").as_bytes(),
                )
                .await?;
            assert_eq!(uploaded.status, StatusCode::NO_CONTENT, "{}", uploaded.body);
        }
        Ok(())
    }

    async fn class_slot(
        &self,
        faculty: &Caller,
        cohort: &str,
        name: &str,
        (day, hour): (i64, i64),
    ) -> Result<String, Box<dyn Error>> {
        let created = self
            .send(
                faculty,
                Method::POST,
                "/class-slots",
                Some(json!({
                    "cohort_id": cohort,
                    "name": name,
                    "starts_at": self.at(day, hour)?,
                    "ends_at": self.at(day, hour + 1)?,
                })),
            )
            .await?;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
        Ok(text(&created.body["id"]))
    }

    async fn publish(
        &self,
        faculty: &Caller,
        lab: &str,
        cohort: &str,
        class_slot: Option<&str>,
    ) -> Result<Answer, Box<dyn Error>> {
        self.send(
            faculty,
            Method::POST,
            &format!("/labs/{lab}/versions/1/assignments"),
            Some(json!({
                "cohort_id": cohort,
                "class_slot_id": class_slot,
                "opens_at": self.at(0, 0)?,
                "due_at": self.at(7, 0)?,
            })),
        )
        .await
    }
}

fn manifest(rung: &str) -> Value {
    let runtime = if rung == "training_slice" {
        "server"
    } else {
        "browser"
    };
    json!({
        "rung": rung,
        "runtime": runtime,
        "memory_mb": null,
        "input_tokens": 512,
        "output_tokens": 128,
    })
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn person(permissions: &[studio_plugin::Permission]) -> Caller {
    Caller::new(
        UserId::from_uuid(Uuid::now_v7()),
        permissions.iter().copied(),
    )
}

fn faculty() -> Caller {
    person(&[CREATE, AUTHOR, PUBLISH, MANAGE_TEAM])
}

fn student() -> Caller {
    person(&[OPEN])
}

fn cohort() -> String {
    Uuid::now_v7().to_string()
}

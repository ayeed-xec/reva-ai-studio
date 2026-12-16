use std::error::Error;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use studio_auth::http::{AuthState, SignInMethod};
use studio_db::TestDb;
use studio_insights::{Insights, VIEW, VIEW_PEOPLE, WEEKLY_REPORT};
use studio_observability::Metrics;
use studio_plugin::events::NotificationWithFiles;
use studio_plugin::{Caller, Clock, EventBus, ManualClock, PluginState, Subscription, UserId};
use studio_ports::fakes::{InMemoryClassRecords, ScriptedInference};
use studio_server::registry::Registry;
use studio_server::runner::JobRunner;
use studio_server::{HostState, router};
use time::{Date, OffsetDateTime};
use tower::ServiceExt;
use uuid::Uuid;

pub type TestResult = Result<(), Box<dyn Error>>;

const WEDNESDAY_NOON: i64 = 1_796_731_200;

pub struct Studio {
    pub app: Router,
    pub state: PluginState,
    pub mailed: Arc<Mutex<Vec<NotificationWithFiles>>>,
    pub records: Arc<InMemoryClassRecords>,
    jobs: JobRunner,
    database: TestDb,
}

pub struct Reply {
    pub status: StatusCode,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

pub async fn studio() -> Result<Studio, Box<dyn Error>> {
    let database = TestDb::new().await?;
    let records = Arc::new(InMemoryClassRecords::new());
    let registry = Registry::new(vec![Box::new(
        Insights::new(Arc::new(ScriptedInference::new())).with_class_records(records.clone()),
    )])?;
    let mailed: Arc<Mutex<Vec<NotificationWithFiles>>> = Arc::default();
    let clock = Arc::new(ManualClock::starting_at(
        OffsetDateTime::from_unix_timestamp(WEDNESDAY_NOON)?,
    ));
    let shared_clock: Arc<dyn Clock> = clock;
    let state = PluginState::new(
        database.db().clone(),
        EventBus::new(
            registry
                .subscriptions()
                .into_iter()
                .chain([recording(Arc::clone(&mailed))]),
        ),
        shared_clock,
    );
    let jobs = JobRunner::new(state.clone(), Arc::new(Metrics::new()?), registry.jobs());
    let app = router::build(
        &registry,
        HostState::new(state.clone(), Arc::new(Metrics::new()?), &registry),
        AuthState::new(database.db().pool().clone(), SignInMethod::Local),
        None,
    );
    Ok(Studio {
        app,
        state,
        mailed,
        records,
        jobs,
        database,
    })
}

pub fn admin() -> Caller {
    Caller::new(
        UserId::from_uuid(Uuid::now_v7()),
        [VIEW, VIEW_PEOPLE, WEEKLY_REPORT],
    )
}

pub fn mentor(id: Uuid) -> Caller {
    Caller::new(UserId::from_uuid(id), [WEEKLY_REPORT])
}

impl Studio {
    pub fn pool(&self) -> &sqlx::PgPool {
        self.database.db().pool()
    }

    pub async fn user(&self, name: &str) -> Result<Uuid, Box<dyn Error>> {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO users (id, display_name, email) VALUES ($1, $2, $3)")
            .bind(id)
            .bind(name)
            .bind(format!("{id}@example.org"))
            .execute(self.pool())
            .await?;
        Ok(id)
    }

    pub async fn grant(&self, user: Uuid, role: &str) -> TestResult {
        sqlx::query(
            "INSERT INTO role_assignments (id, user_id, role_id, scope, source)
             SELECT $1, $2, id, 'global', 'admin' FROM roles WHERE key = $3",
        )
        .bind(Uuid::now_v7())
        .bind(user)
        .bind(role)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn revoke(&self, user: Uuid, role: &str) -> TestResult {
        sqlx::query(
            "UPDATE role_assignments SET expires_at = '2000-01-01T00:00:00Z'
             WHERE user_id = $1 AND role_id = (SELECT id FROM roles WHERE key = $2)",
        )
        .bind(user)
        .bind(role)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn person(
        &self,
        name: &str,
        role: &str,
        batch: (Uuid, &str),
        relation: &str,
    ) -> Result<Uuid, Box<dyn Error>> {
        let id = self.user(name).await?;
        sqlx::query(
            "INSERT INTO insights_people (user_id, pseudonym, display_name, role, cohorts, joined_on)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(id)
        .bind(format!("P-{}", &id.simple().to_string()[20..]))
        .bind(name)
        .bind(role)
        .bind(batch.1)
        .bind(Date::from_calendar_date(2026, time::Month::January, 5)?)
        .execute(self.pool())
        .await?;
        sqlx::query(
            "INSERT INTO insights_memberships (user_id, cohort_id, cohort, relation) VALUES ($1, $2, $3, $4)",
        )
        .bind(id)
        .bind(batch.0)
        .bind(batch.1)
        .bind(relation)
        .execute(self.pool())
        .await?;
        if relation == "faculty" {
            self.records.batch(batch.0, batch.1, &[id]);
        } else {
            self.records.batch(batch.0, batch.1, &[]);
        }
        Ok(id)
    }

    pub async fn activity(
        &self,
        user: Uuid,
        day: Date,
        completions: i64,
        gpu_hours: f64,
    ) -> TestResult {
        sqlx::query(
            "INSERT INTO insights_daily (day, user_id, signins, requests, lab_starts, lab_completions, graded,
                                         points_earned, points_possible, gpu_hours)
             VALUES ($1, $2, 1, 4, 1, $3, 1, 8, 10, $4)",
        )
        .bind(day)
        .bind(user)
        .bind(completions)
        .bind(gpu_hours)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn get(&self, caller: &Caller, uri: &str) -> Result<Reply, Box<dyn Error>> {
        let response = self
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(uri)
                    .extension(caller.clone())
                    .body(Body::empty())?,
            )
            .await?;
        let status = response.status();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let bytes = to_bytes(response.into_body(), usize::MAX).await?.to_vec();
        Ok(Reply {
            status,
            content_type,
            bytes,
        })
    }

    pub async fn settle(&self) -> TestResult {
        let mut idle = 0;
        while idle < 4 {
            if self.jobs.tick().await?.is_some() {
                idle = 0;
            } else {
                idle += 1;
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        }
        Ok(())
    }
}

fn recording(log: Arc<Mutex<Vec<NotificationWithFiles>>>) -> Subscription {
    Subscription::new(
        "tests.record_mail_with_files",
        move |event: NotificationWithFiles, _state: PluginState| {
            let log = Arc::clone(&log);
            async move {
                log.lock().map_err(|error| error.to_string())?.push(event);
                Ok::<(), String>(())
            }
        },
    )
}

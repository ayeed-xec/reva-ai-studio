use std::error::Error;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use studio_auth::http::{AuthState, LOCAL_SIGN_IN_PATH, SignInMethod};
use studio_auth::local::NewLocalAccount;
use studio_auth::persona::Persona;
use studio_auth::secret::SecretString;
use studio_auth::service;
use studio_db::TestDb;
use studio_observability::Metrics;
use studio_people::People;
use studio_plugin::events::{AccountDisabled, NotificationRequested};
use studio_plugin::{Clock, EventBus, ManualClock, PluginState, Subscription};
use studio_server::registry::Registry;
use studio_server::{HostState, router};
use time::OffsetDateTime;
use tower::ServiceExt;
use uuid::Uuid;

pub type TestResult = Result<(), Box<dyn Error>>;

const MONDAY_NINE_AM: i64 = 1_796_115_600;
const PASSWORD: &str = "fixture password for every persona";

pub struct Host {
    app: Router,
    pub clock: Arc<ManualClock>,
    pub told: Arc<Mutex<Vec<NotificationRequested>>>,
    pub disabled: Arc<Mutex<Vec<AccountDisabled>>>,
    database: TestDb,
}

pub struct Session {
    pub user_id: Uuid,
    username: String,
    cookie: String,
}

pub struct Answer {
    pub status: StatusCode,
    pub text: String,
}

impl Answer {
    pub fn json(&self) -> Result<Value, Box<dyn Error>> {
        Ok(serde_json::from_str(&self.text)?)
    }
}

impl Host {
    pub async fn start() -> Result<Self, Box<dyn Error>> {
        Self::serving(People::new()).await
    }

    pub async fn serving(people: People) -> Result<Self, Box<dyn Error>> {
        let database = TestDb::new().await?;
        let registry = Registry::new(vec![Box::new(people)])?;
        let clock = Arc::new(ManualClock::starting_at(
            OffsetDateTime::from_unix_timestamp(MONDAY_NINE_AM)?,
        ));
        let shared_clock: Arc<dyn Clock> = clock.clone();
        let told: Arc<Mutex<Vec<NotificationRequested>>> = Arc::default();
        let disabled: Arc<Mutex<Vec<AccountDisabled>>> = Arc::default();
        let state = PluginState::new(
            database.db().clone(),
            EventBus::new(registry.subscriptions().into_iter().chain([
                recording("tests.record_notifications", Arc::clone(&told)),
                recording("tests.record_disabled_accounts", Arc::clone(&disabled)),
            ])),
            shared_clock,
        );
        let app = router::build(
            &registry,
            HostState::new(state, Arc::new(Metrics::new()?), &registry),
            AuthState::new(database.db().pool().clone(), SignInMethod::Local),
            None,
        );
        Ok(Self {
            app,
            clock,
            told,
            disabled,
            database,
        })
    }

    pub async fn heard<E: Clone>(
        &self,
        log: &Arc<Mutex<Vec<E>>>,
    ) -> Result<Vec<E>, Box<dyn Error>> {
        for _ in 0..40 {
            let seen = log.lock().map_err(|error| error.to_string())?.clone();
            if !seen.is_empty() {
                return Ok(seen);
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        Ok(Vec::new())
    }

    pub fn pool(&self) -> &PgPool {
        self.database.db().pool()
    }

    pub async fn role_id(&self, key: &str) -> Result<String, Box<dyn Error>> {
        let id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE key = $1")
            .bind(key)
            .fetch_one(self.pool())
            .await?;
        Ok(id.to_string())
    }

    pub async fn sign_in(
        &self,
        persona: Persona,
        display_name: &str,
    ) -> Result<Session, Box<dyn Error>> {
        let username = display_name.to_lowercase().replace(' ', ".");
        let user_id = service::create_local_account(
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
        self.log_in(user_id.as_uuid(), username).await
    }

    pub async fn sign_in_again(&self, session: &Session) -> Result<Session, Box<dyn Error>> {
        self.log_in(session.user_id, session.username.clone()).await
    }

    async fn log_in(&self, user_id: Uuid, username: String) -> Result<Session, Box<dyn Error>> {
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
            user_id,
            username,
            cookie,
        })
    }

    pub async fn send(
        &self,
        session: Option<&Session>,
        method: Method,
        uri: &str,
        body: Option<&Value>,
    ) -> Result<Answer, Box<dyn Error>> {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(session) = session {
            builder = builder.header(header::COOKIE, &session.cookie);
        }
        let request = match body {
            Some(body) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(body)?))?,
            None => builder.body(Body::empty())?,
        };
        let response = self.app.clone().oneshot(request).await?;
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await?;
        Ok(Answer {
            status,
            text: String::from_utf8(bytes.to_vec())?,
        })
    }

    pub async fn create_batch(
        &self,
        admin: &Session,
        name: &str,
    ) -> Result<String, Box<dyn Error>> {
        let answer = self
            .send(
                Some(admin),
                Method::POST,
                "/api/people/cohorts",
                Some(&json!({ "name": name, "programme": "CSE AIML", "year_of_study": 3 })),
            )
            .await?;
        if answer.status != StatusCode::CREATED {
            return Err(format!(
                "creating {name} answered {}: {}",
                answer.status, answer.text
            )
            .into());
        }
        Ok(answer.json()?["id"]
            .as_str()
            .ok_or("the new batch has no id")?
            .to_owned())
    }
}

pub fn roster(rows: &[(&str, &str, &str)]) -> Value {
    let lines = rows
        .iter()
        .map(|(roll_number, name, email)| format!("{roll_number},{name},{email}\n"))
        .collect::<Vec<_>>()
        .concat();
    json!({ "csv": format!("roll_number,name,email\n{lines}") })
}

fn recording<E: studio_plugin::Event + Clone>(
    name: &'static str,
    log: Arc<Mutex<Vec<E>>>,
) -> Subscription {
    Subscription::new(name, move |event: E, _state: PluginState| {
        let log = Arc::clone(&log);
        async move {
            log.lock().map_err(|error| error.to_string())?.push(event);
            Ok::<(), String>(())
        }
    })
}

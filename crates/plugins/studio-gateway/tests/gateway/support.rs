use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request, Response, StatusCode, header};
use serde_json::{Value, json};
use studio_auth::http::{AuthState, SignInMethod};
use studio_auth::local::NewLocalAccount;
use studio_auth::persona::Persona;
use studio_auth::secret::SecretString;
use studio_auth::service::create_local_account;
use studio_db::TestDb;
use studio_gateway::{
    CONFIGURE, ClassModelUsage, Gateway, NoPrivateModels, PrivateModels, USE, USE_RESEARCH_MODELS,
};
use studio_observability::Metrics;
use studio_plugin::{Caller, Clock, EventBus, JobHandler, ManualClock, PluginState, UserId};
use studio_ports::fakes::{InMemoryLabAccess, ScriptedInference};
use studio_ports::inference::{InferenceBackend, ModelId, Tier};
use studio_ports::labs::LabAccess;
use studio_server::registry::Registry;
use studio_server::{HostState, router};
use time::OffsetDateTime;
use tower::ServiceExt;
use uuid::Uuid;

pub type Failure = Box<dyn Error + Send + Sync>;
pub type TestResult = Result<(), Failure>;

pub const MODEL: &str = "student-chat";
pub const RESEARCH_MODEL: &str = "researcher-llm";
const MONDAY_NINE_AM: i64 = 1_796_115_600;
const USAGE_WAIT: Duration = Duration::from_secs(5);

pub struct Lab {
    pub app: Router,
    pub state: PluginState,
    pub clock: Arc<ManualClock>,
    pub jobs: Vec<JobHandler>,
    pub usage: ClassModelUsage,
    database: TestDb,
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub text: String,
}

impl Reply {
    pub fn json(&self) -> Result<Value, serde_json::Error> {
        serde_json::from_str(&self.text)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }

    pub fn events(&self) -> Vec<String> {
        self.text
            .lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .map(str::to_owned)
            .collect()
    }
}

pub fn backend() -> Result<ScriptedInference, Failure> {
    Ok(ScriptedInference::new().with_chat_model(Tier::Student, ModelId::new(MODEL)?))
}

pub fn both_tiers() -> Result<ScriptedInference, Failure> {
    Ok(backend()?.with_chat_model(Tier::Researcher, ModelId::new(RESEARCH_MODEL)?))
}

pub fn words(count: usize) -> Vec<String> {
    (0..count).map(|index| format!(" w{index}")).collect()
}

pub fn student() -> Caller {
    Caller::new(UserId::from_uuid(Uuid::now_v7()), [USE])
}

pub fn researcher() -> Caller {
    Caller::new(
        UserId::from_uuid(Uuid::now_v7()),
        [USE, USE_RESEARCH_MODELS],
    )
}

pub fn admin() -> Caller {
    Caller::new(UserId::from_uuid(Uuid::now_v7()), [CONFIGURE])
}

pub fn question(text: &str) -> Value {
    json!({ "model": MODEL, "messages": [{ "role": "user", "content": text }], "stream": true })
}

pub async fn lab(backend: ScriptedInference) -> Result<Lab, Failure> {
    lab_with(Arc::new(backend)).await
}

pub fn labs_open_to_everyone() -> InMemoryLabAccess {
    let labs = InMemoryLabAccess::new();
    for code in ["g03-plantvillage", "g09-class", "g09-sentiment"] {
        labs.open_to_everyone(code, Uuid::now_v7());
    }
    labs
}

pub async fn lab_with(backend: Arc<dyn InferenceBackend>) -> Result<Lab, Failure> {
    lab_with_access(backend, Arc::new(labs_open_to_everyone())).await
}

pub async fn lab_with_access(
    backend: Arc<dyn InferenceBackend>,
    labs: Arc<dyn LabAccess>,
) -> Result<Lab, Failure> {
    lab_with_private(backend, labs, Arc::new(NoPrivateModels)).await
}

pub async fn lab_with_private(
    backend: Arc<dyn InferenceBackend>,
    labs: Arc<dyn LabAccess>,
    private: Arc<dyn PrivateModels>,
) -> Result<Lab, Failure> {
    let database = TestDb::new().await?;
    let gateway = Gateway::with_private_models(backend, labs, private);
    let usage = gateway.class_model_usage(database.db().pool().clone());
    let registry = Registry::new(vec![Box::new(gateway)])?;
    let clock = Arc::new(ManualClock::starting_at(
        OffsetDateTime::from_unix_timestamp(MONDAY_NINE_AM)?,
    ));
    let shared_clock: Arc<dyn Clock> = clock.clone();
    let state = PluginState::new(
        database.db().clone(),
        EventBus::new(registry.subscriptions()),
        shared_clock,
    );
    let app = router::build(
        &registry,
        HostState::new(state.clone(), Arc::new(Metrics::new()?), &registry),
        AuthState::new(database.db().pool().clone(), SignInMethod::Local),
        None,
    );
    Ok(Lab {
        app,
        state,
        clock,
        jobs: registry.jobs(),
        usage,
        database,
    })
}

pub fn request(
    caller: &Caller,
    method: Method,
    uri: &str,
    body: Option<&Value>,
    lab_token: Option<&str>,
) -> Result<Request<Body>, Failure> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .extension(caller.clone());
    if let Some(token) = lab_token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    Ok(match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(body)?))?,
        None => builder.body(Body::empty())?,
    })
}

pub fn chat(
    caller: &Caller,
    body: &Value,
    lab_token: Option<&str>,
) -> Result<Request<Body>, Failure> {
    request(
        caller,
        Method::POST,
        "/api/gateway/v1/chat/completions",
        Some(body),
        lab_token,
    )
}

impl Lab {
    pub async fn enrolled_student(&self) -> Result<Caller, Failure> {
        self.enrolled(Persona::Student).await
    }

    pub async fn enrolled(&self, persona: Persona) -> Result<Caller, Failure> {
        let name = format!("{}-{}", persona.key(), Uuid::now_v7().simple());
        let user = create_local_account(
            self.state.db.pool(),
            NewLocalAccount {
                username: name.clone(),
                password: SecretString::new("a long enough password for tests"),
                display_name: name,
                persona,
            },
            self.clock.now(),
        )
        .await?;
        Ok(Caller::new(UserId::from_uuid(user.as_uuid()), [USE]))
    }

    pub async fn create_key(
        &self,
        caller: &Caller,
        name: &str,
        days: u32,
    ) -> Result<Reply, Failure> {
        self.call(
            caller,
            Method::POST,
            "/api/gateway/access-keys",
            Some(&json!({ "name": name, "lifetime_days": days })),
        )
        .await
    }

    pub async fn key_secret(&self, caller: &Caller) -> Result<String, Failure> {
        let created = self.create_key(caller, "My laptop", 90).await?;
        created.json()?["secret"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("no key was created: {}", created.text).into())
    }

    pub async fn with_key(
        &self,
        secret: &str,
        method: Method,
        uri: &str,
        body: Option<&Value>,
    ) -> Result<Reply, Failure> {
        let builder = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {secret}"));
        let request = match body {
            Some(body) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(body)?))?,
            None => builder.body(Body::empty())?,
        };
        self.send(request).await
    }

    pub async fn open(&self, request: Request<Body>) -> Result<Response<Body>, Failure> {
        Ok(self.app.clone().oneshot(request).await?)
    }

    pub async fn call(
        &self,
        caller: &Caller,
        method: Method,
        uri: &str,
        body: Option<&Value>,
    ) -> Result<Reply, Failure> {
        self.send(request(caller, method, uri, body, None)?).await
    }

    pub async fn ask(
        &self,
        caller: &Caller,
        body: &Value,
        lab_token: Option<&str>,
    ) -> Result<Reply, Failure> {
        self.send(chat(caller, body, lab_token)?).await
    }

    pub async fn send(&self, request: Request<Body>) -> Result<Reply, Failure> {
        let response = self.open(request).await?;
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await?;
        Ok(Reply {
            status,
            headers,
            text: String::from_utf8(bytes.to_vec())?,
        })
    }

    pub async fn configure(&self, change: impl FnOnce(&mut Value)) -> Result<Value, Failure> {
        let admin = admin();
        let mut settings = self
            .call(&admin, Method::GET, "/api/gateway/settings", None)
            .await?
            .json()?;
        change(&mut settings);
        let saved = self
            .call(
                &admin,
                Method::PUT,
                "/api/gateway/settings",
                Some(&settings),
            )
            .await?;
        if saved.status != StatusCode::OK {
            return Err(format!("settings were refused: {}", saved.text).into());
        }
        Ok(saved.json()?)
    }

    pub async fn set_lab(
        &self,
        lab: &str,
        priority: &str,
        completion_tokens: u32,
    ) -> Result<(), Failure> {
        let saved = self
            .call(
                &admin(),
                Method::PUT,
                &format!("/api/gateway/labs/{lab}"),
                Some(&json!({
                    "priority": priority,
                    "caps": { "prompt_tokens": 512, "completion_tokens": completion_tokens }
                })),
            )
            .await?;
        if saved.status != StatusCode::OK {
            return Err(format!("lab caps were refused: {}", saved.text).into());
        }
        Ok(())
    }

    pub async fn mint(&self, caller: &Caller, lab: &str) -> Result<String, Failure> {
        let minted = self
            .call(
                caller,
                Method::POST,
                "/api/gateway/tokens",
                Some(&json!({ "lab_id": lab })),
            )
            .await?;
        if minted.status != StatusCode::CREATED {
            return Err(format!("no token was minted: {}", minted.text).into());
        }
        minted.json()?["secret"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "the minted token has no secret".into())
    }

    pub async fn usage_rows(&self, expected: usize) -> Result<Vec<UsageRow>, Failure> {
        let started = tokio::time::Instant::now();
        loop {
            let rows: Vec<UsageRow> = sqlx::query_as(
                "SELECT user_id, lab_id, priority::text AS priority, outcome::text AS outcome,
                        requested_completion_tokens, granted_completion_tokens, completion_tokens
                 FROM gateway_usage ORDER BY created_at, id",
            )
            .fetch_all(self.database.db().pool())
            .await?;
            if rows.len() >= expected || started.elapsed() > USAGE_WAIT {
                return Ok(rows);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
pub struct UsageRow {
    pub user_id: Uuid,
    pub lab_id: Option<String>,
    pub priority: String,
    pub outcome: String,
    pub requested_completion_tokens: Option<i32>,
    pub granted_completion_tokens: i32,
    pub completion_tokens: i32,
}

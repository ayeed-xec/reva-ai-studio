use std::error::Error;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use studio_admin::Admin;
use studio_auth::http::{AuthState, LOCAL_SIGN_IN_PATH, SignInMethod};
use studio_auth::local::NewLocalAccount;
use studio_auth::persona::Persona;
use studio_auth::sealed::SealedSecrets;
use studio_auth::secret::{SecretSource, SecretString};
use studio_auth::service;
use studio_chat::Chat;
use studio_db::TestDb;
use studio_extensions::{
    Extensions, InstallationSecrets, Setup, SigningKeys, forward_grades_released,
    forward_lab_published,
};
use studio_labs::Labs;
use studio_monitoring::Monitoring;
use studio_observability::langfuse::Langfuse;
use studio_observability::{IntCounter, Metrics};
use studio_people::People;
use studio_plugin::{
    Caller, Clock, EventBus, Features, ManualClock, Permission, Plugin, PluginState, UserId,
};
use studio_ports::fakes::{
    InMemoryBlobStore, InMemoryLabAccess, InMemoryModelUse, InMemoryRoster, InMemorySubmissions,
    InMemoryWorkProgress, RecordedMetrics, ScriptedInference,
};
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::inference::{ModelId, Tier};
use studio_releases::Releases;
use studio_server::registry::Registry;
use studio_server::settings::{self, FromFile, Reconnect, Restart, Settings};
use studio_server::{HostState, router};
use time::{OffsetDateTime, UtcOffset};
use tower::ServiceExt;
use url::Url;
use uuid::Uuid;

pub type TestResult = Result<(), Box<dyn Error>>;

const MONDAY_NINE_AM: i64 = 1_796_115_600;
pub const HOST_URL: &str = "https://studio.test";
pub const SIGNING_SEED: [u8; 32] = [7; 32];
pub const PASSWORD: &str = "fixture password for every persona";

pub struct Host {
    pub app: Router,
    pub state: PluginState,
    pub clock: Arc<ManualClock>,
    pub metrics: Arc<Metrics>,
    pub registry: Registry,
    database: TestDb,
}

pub struct Studio {
    pub secrets: Arc<dyn SecretSource>,
    pub restart: Restart,
    pub langfuse: Arc<Langfuse>,
}

pub const EMERGENCY_ADMIN: &str = "fixture.emergency";

pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub text: String,
}

pub async fn host(plugins: Vec<Box<dyn Plugin>>) -> Result<Host, Box<dyn Error>> {
    host_serving(plugins, None).await
}

pub async fn host_serving(
    plugins: Vec<Box<dyn Plugin>>,
    web_dir: Option<&Path>,
) -> Result<Host, Box<dyn Error>> {
    let database = TestDb::new().await?;
    Ok(host_built(database, plugins, web_dir, false, None)?.0)
}

pub fn host_over(database: TestDb, plugins: Vec<Box<dyn Plugin>>) -> Result<Host, Box<dyn Error>> {
    Ok(host_built(database, plugins, None, false, None)?.0)
}

pub async fn host_with_settings(
    plugins: Vec<Box<dyn Plugin>>,
    from_file: FromFile,
    reconnect: Option<Reconnect>,
) -> Result<(Host, Studio), Box<dyn Error>> {
    let database = TestDb::new().await?;
    let key_file = std::env::temp_dir().join(format!("studio-key-{}", Uuid::new_v4()));
    let secrets: Arc<dyn SecretSource> =
        Arc::new(SealedSecrets::open(database.db().pool().clone(), &key_file).await?);
    let studio = Studio {
        secrets,
        restart: Restart::new(),
        langfuse: Langfuse::start(
            reqwest::Client::new(),
            None,
            IntCounter::new("langfuse_dropped", "dropped")?,
        ),
    };
    let host = host_built(
        database,
        plugins,
        None,
        false,
        Some((
            Studio {
                secrets: Arc::clone(&studio.secrets),
                restart: studio.restart.clone(),
                langfuse: Arc::clone(&studio.langfuse),
            },
            from_file,
            reconnect,
        )),
    )?
    .0;
    Ok((host, studio))
}

pub async fn host_with_extensions() -> Result<(Host, Extensions), Box<dyn Error>> {
    let plugins: Vec<Box<dyn Plugin>> = vec![
        Box::new(People::new()),
        Box::new(Admin::new(Arc::new(ScriptedInference::new()))),
        Box::new(Labs::new(
            Arc::new(InMemoryBlobStore::new()),
            Arc::new(InMemoryRoster::new()),
            Arc::new(InMemorySubmissions::new()),
            Arc::new(InMemoryWorkProgress::new()),
            Arc::new(InMemoryModelUse::new(NonZeroU32::MIN)),
        )),
    ];
    let database = TestDb::new().await?;
    let (host, extensions) = host_built(database, plugins, None, true, None)?;
    Ok((
        host,
        extensions.ok_or("the host was built without extensions")?,
    ))
}

fn host_built(
    database: TestDb,
    plugins: Vec<Box<dyn Plugin>>,
    web_dir: Option<&Path>,
    with_extensions: bool,
    studio: Option<(Studio, FromFile, Option<Reconnect>)>,
) -> Result<(Host, Option<Extensions>), Box<dyn Error>> {
    let registry = Registry::new(plugins)?;
    let clock = Arc::new(ManualClock::starting_at(
        OffsetDateTime::from_unix_timestamp(MONDAY_NINE_AM)?,
    ));
    let shared_clock: Arc<dyn Clock> = clock.clone();
    let features = Features::new();
    let auth = AuthState::new(database.db().pool().clone(), SignInMethod::Local);
    let auth = match &studio {
        Some(_) => auth.with_emergency_admin(EMERGENCY_ADMIN),
        None => auth,
    };
    let settings = studio
        .map(|(studio, from_file, reconnect)| {
            Settings::new(settings::Setup {
                auth: auth.clone(),
                secrets: studio.secrets,
                pool: database.db().pool().clone(),
                clock: Arc::clone(&shared_clock),
                public_url: Url::parse(HOST_URL)?,
                from_file,
                emergency_admin: Some(EMERGENCY_ADMIN.to_owned()),
                restart: studio.restart,
                reconnect,
            })
            .map(|settings| settings.with_langfuse(studio.langfuse))
            .map_err(Box::<dyn Error>::from)
        })
        .transpose()?;
    let extensions = with_extensions
        .then(|| {
            Extensions::new(Setup {
                pool: database.db().pool().clone(),
                clock: Arc::clone(&shared_clock),
                public_url: Url::parse(HOST_URL)?,
                keys: SigningKeys::from_seed("test-2026", &SIGNING_SEED)?,
                secrets: InstallationSecrets::new(&SIGNING_SEED),
                schedule_offset: UtcOffset::UTC,
                core_ids: registry.ids().map(str::to_owned).collect(),
                features: features.clone(),
            })
            .map_err(Box::<dyn Error>::from)
        })
        .transpose()?;
    let subscriptions = registry
        .subscriptions()
        .into_iter()
        .chain(extensions.clone().map(forward_lab_published))
        .chain(extensions.clone().map(forward_grades_released));
    let state = PluginState::new(
        database.db().clone(),
        EventBus::new(subscriptions),
        shared_clock,
    )
    .with_features(features);
    let metrics = Arc::new(Metrics::new()?);
    let host_state = HostState::new(state.clone(), Arc::clone(&metrics), &registry);
    let host_state = match extensions.clone() {
        Some(extensions) => host_state.with_extensions(extensions),
        None => host_state,
    };
    let host_state = match settings {
        Some(settings) => host_state.with_settings(settings),
        None => host_state,
    };
    let app = router::build(&registry, host_state, auth, web_dir);
    let host = Host {
        app,
        state,
        clock,
        metrics,
        registry,
        database,
    };
    Ok((host, extensions))
}

pub fn caller(permissions: &[Permission]) -> Caller {
    Caller::new(
        UserId::from_uuid(Uuid::now_v7()),
        permissions.iter().copied(),
    )
}

pub fn request(
    method: Method,
    uri: &str,
    caller: Option<Caller>,
    body: Option<&Value>,
) -> Result<Request<Body>, Box<dyn Error>> {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(caller) = caller {
        builder = builder.extension(caller);
    }
    let request = match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(body)?))?,
        None => builder.body(Body::empty())?,
    };
    Ok(request)
}

pub async fn answer(app: &Router, request: Request<Body>) -> Result<Answer, Box<dyn Error>> {
    let response = app.clone().oneshot(request).await?;
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), usize::MAX).await?;
    Ok(Answer {
        status,
        headers,
        text: String::from_utf8(bytes.to_vec())?,
    })
}

impl Host {
    pub async fn send(
        &self,
        method: Method,
        uri: &str,
        caller: Option<Caller>,
        body: Option<&Value>,
    ) -> Result<Answer, Box<dyn Error>> {
        answer(&self.app, request(method, uri, caller, body)?).await
    }

    pub fn pool(&self) -> &PgPool {
        self.database.db().pool()
    }

    pub async fn sign_in(&self, persona: Persona) -> Result<String, Box<dyn Error>> {
        let username = format!("fixture.{}", persona.label().to_lowercase());
        service::create_local_account(
            self.pool(),
            NewLocalAccount {
                username: username.clone(),
                password: SecretString::new(PASSWORD),
                display_name: format!("Fixture {}", persona.label()),
                persona,
            },
            OffsetDateTime::now_utc(),
        )
        .await?;
        let answer = self
            .send(
                Method::POST,
                LOCAL_SIGN_IN_PATH,
                None,
                Some(&json!({ "username": username, "password": PASSWORD })),
            )
            .await?;
        if answer.status != StatusCode::NO_CONTENT {
            return Err(format!("signing in as {username} answered {}", answer.status).into());
        }
        Ok(answer
            .headers
            .get(header::SET_COOKIE)
            .ok_or("signing in set no cookie")?
            .to_str()?
            .split(';')
            .next()
            .ok_or("the session cookie is empty")?
            .to_owned())
    }

    pub async fn send_as(
        &self,
        cookie: &str,
        method: Method,
        uri: &str,
        body: Option<&Value>,
    ) -> Result<Answer, Box<dyn Error>> {
        let mut request = request(method, uri, None, body)?;
        request
            .headers_mut()
            .insert(header::COOKIE, cookie.parse()?);
        answer(&self.app, request).await
    }
}

impl Host {
    pub async fn upload_as(
        &self,
        cookie: &str,
        uri: &str,
        bytes: Vec<u8>,
    ) -> Result<Answer, Box<dyn Error>> {
        let request = Request::builder()
            .method(Method::POST)
            .uri(uri)
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(Body::from(bytes))?;
        answer(&self.app, request).await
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
            .ok_or("the response has no x-request-id header")?
            .to_str()?)
    }
}

pub struct R0 {
    pub host: Host,
    pub inference: Arc<ScriptedInference>,
    pub metrics: Arc<RecordedMetrics>,
    pub gpus: Vec<GpuDevice>,
}

pub const STUDENT_MODEL: &str = "fixture-student-chat";
pub const RESEARCH_MODEL: &str = "fixture-research-chat";

pub async fn tiered_chat_host() -> Result<Host, Box<dyn Error>> {
    let embed = ModelId::new("fixture-embed")?;
    let inference = Arc::new(
        ScriptedInference::new()
            .with_chat_model(Tier::Student, ModelId::new(STUDENT_MODEL)?)
            .with_embedding_model(Tier::Student, embed.clone())
            .with_chat_model(Tier::Researcher, ModelId::new(RESEARCH_MODEL)?)
            .with_embedding_model(Tier::Researcher, embed)
            .with_reply(["Hi", " there."]),
    );
    let gateway =
        studio_gateway::Gateway::new(inference.clone(), Arc::new(InMemoryLabAccess::new()));
    let meter = gateway.chat_meter();
    host(vec![
        Box::new(Chat::new(
            inference,
            meter,
            Arc::new(InMemoryRoster::new()),
            Arc::new(InMemoryBlobStore::new()),
        )),
        Box::new(gateway),
    ])
    .await
}

pub struct TeachingChat {
    pub host: Host,
    pub inference: Arc<ScriptedInference>,
    pub roster: Arc<InMemoryRoster>,
}

pub const VISION_MODEL: &str = "fixture-vision-chat";

pub async fn teaching_chat_host() -> Result<TeachingChat, Box<dyn Error>> {
    let inference = Arc::new(
        ScriptedInference::new()
            .with_chat_model(Tier::Student, ModelId::new(STUDENT_MODEL)?)
            .with_vision_model(Tier::Student, ModelId::new(VISION_MODEL)?)
            .with_reply(["Hi."]),
    );
    let roster = Arc::new(InMemoryRoster::new());
    let gateway =
        studio_gateway::Gateway::new(inference.clone(), Arc::new(InMemoryLabAccess::new()));
    let meter = gateway.chat_meter();
    let host = host(vec![
        Box::new(Chat::new(
            inference.clone(),
            meter,
            roster.clone(),
            Arc::new(InMemoryBlobStore::new()),
        )),
        Box::new(gateway),
        Box::new(Labs::new(
            Arc::new(InMemoryBlobStore::new()),
            roster.clone(),
            Arc::new(InMemorySubmissions::new()),
            Arc::new(InMemoryWorkProgress::new()),
            Arc::new(InMemoryModelUse::new(NonZeroU32::MIN)),
        )),
        Box::new(People::new()),
    ])
    .await?;
    Ok(TeachingChat {
        host,
        inference,
        roster,
    })
}

pub async fn usage_tiers(
    host: &Host,
    expected: usize,
) -> Result<Vec<(String, Option<String>)>, Box<dyn Error>> {
    let started = tokio::time::Instant::now();
    loop {
        let rows: Vec<(String, Option<String>)> =
            sqlx::query_as("SELECT model, tier FROM gateway_usage")
                .fetch_all(host.pool())
                .await?;
        if rows.len() >= expected || started.elapsed() > std::time::Duration::from_secs(5) {
            return Ok(rows);
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

pub async fn r0_host() -> Result<R0, Box<dyn Error>> {
    let inference = Arc::new(
        ScriptedInference::new()
            .with_chat_model(Tier::Student, ModelId::new(STUDENT_MODEL)?)
            .with_reply(["Gradient", " descent", " steps", " downhill."]),
    );
    let metrics = Arc::new(RecordedMetrics::new());
    let node_a = NodeName::new("gpu-node-a")?;
    let node_b = NodeName::new("gpu-node-b")?;
    let gpus = vec![
        GpuDevice::whole(node_a.clone(), 0),
        GpuDevice::whole(node_a, 1),
        GpuDevice::whole(node_b.clone(), 0),
        GpuDevice::mig(node_b, 1, 2),
    ];
    let plugins: Vec<Box<dyn Plugin>> = vec![
        Box::new(Chat::new(
            inference.clone(),
            studio_gateway::Gateway::new(inference.clone(), Arc::new(InMemoryLabAccess::new()))
                .chat_meter(),
            Arc::new(InMemoryRoster::new()),
            Arc::new(InMemoryBlobStore::new()),
        )),
        Box::new(Monitoring::new(
            metrics.clone(),
            inference.clone(),
            gpus.clone(),
        )),
        Box::new(People::new()),
        Box::new(Releases::bundled()?),
    ];
    Ok(R0 {
        host: host(plugins).await?,
        inference,
        metrics,
        gpus,
    })
}

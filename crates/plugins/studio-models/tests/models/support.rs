use std::error::Error;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::{Method, StatusCode, header};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use sqlx::PgPool;
use studio_auth::sealed::SealedSecrets;
use studio_auth::secret::SecretSource;
use studio_compute::fakes::InMemoryCompute;
use studio_compute::names::{Namespace, ResourceName};
use studio_db::TestDb;
use studio_models::booking::{Booking, Bookings, BookingsError};
use studio_models::{Engines, Models, ModelsConfig, ModelsParts, OWN, REVIEW, Settings};
use studio_plugin::{
    Caller, Clock, EventBus, ManualClock, Permission, Plugin, PluginState, UserId,
};
use studio_ports::gpu::NodeName;
use studio_ports::inference::{
    ChatRequest, CompletionRequest, EmbeddingRequest, Embeddings, InferenceBackend, InferenceError,
    ModelId, ModelInfo, ModelKind, Tier, TokenStream, ToolChatError, ToolChatRequest,
    ToolTokenStream,
};
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;
use uuid::Uuid;

pub type TestResult = Result<(), Box<dyn Error>>;

pub const GIB: u64 = 1_024 * 1_024 * 1_024;
pub const NAMESPACE: &str = "reva-finetune";
const MONDAY_NINE_AM: i64 = 1_796_115_600;
pub const CONFIG: &[u8] = br#"{"architectures": ["LlamaForCausalLM"]}"#;
pub const TOKENIZER: &[u8] = b"{\"version\": \"1.0\"}";
pub const WEIGHTS: &[u8] = b"safetensors-fixture-weights";

#[derive(Default)]
pub struct Shared {
    served: Mutex<Vec<(Tier, ModelId)>>,
}

impl Shared {
    pub fn serve(&self, tier: Tier, name: &str) -> TestResult {
        self.served
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((tier, ModelId::new(name)?));
        Ok(())
    }
}

#[async_trait]
impl InferenceBackend for Shared {
    async fn models(&self, tier: Tier) -> Result<Vec<ModelInfo>, InferenceError> {
        Ok(self
            .served
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|(served, _)| *served == tier)
            .map(|(_, id)| ModelInfo {
                id: id.clone(),
                kind: ModelKind::Chat,
                vision: false,
                context_tokens: None,
            })
            .collect())
    }

    async fn chat(
        &self,
        _tier: Tier,
        _request: ChatRequest,
    ) -> Result<TokenStream, InferenceError> {
        Err(InferenceError::Unavailable("not used".to_owned()))
    }

    async fn chat_with_tools(
        &self,
        _tier: Tier,
        _request: ToolChatRequest,
    ) -> Result<ToolTokenStream, ToolChatError> {
        Err(InferenceError::Unavailable("not used".to_owned()).into())
    }

    async fn complete(
        &self,
        _tier: Tier,
        _request: CompletionRequest,
    ) -> Result<TokenStream, InferenceError> {
        Err(InferenceError::Unavailable("not used".to_owned()))
    }

    async fn embed(
        &self,
        _tier: Tier,
        _request: EmbeddingRequest,
    ) -> Result<Embeddings, InferenceError> {
        Err(InferenceError::Unavailable("not used".to_owned()))
    }
}

#[derive(Default)]
pub struct Booked {
    bookings: Mutex<Vec<Booking>>,
    closed: Mutex<Vec<Uuid>>,
}

impl Booked {
    fn all(&self) -> Vec<Booking> {
        self.bookings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn closed(&self) -> Vec<Uuid> {
        self.closed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl Bookings for Booked {
    async fn booking(&self, id: Uuid) -> Result<Option<Booking>, BookingsError> {
        Ok(self.all().into_iter().find(|booking| booking.id == id))
    }

    async fn active_for(
        &self,
        holder: UserId,
        now: OffsetDateTime,
    ) -> Result<Vec<Booking>, BookingsError> {
        Ok(self
            .all()
            .into_iter()
            .filter(|booking| {
                booking.holder == holder && booking.starts_at <= now && now < booking.ends_at
            })
            .collect())
    }

    async fn close_session(&self, id: Uuid) -> Result<(), BookingsError> {
        self.closed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(id);
        Ok(())
    }
}

pub struct Studio {
    pub clock: Arc<ManualClock>,
    pub compute: Arc<InMemoryCompute>,
    pub bookings: Arc<Booked>,
    pub shared: Arc<Shared>,
    pub engines: Engines,
    pub state: PluginState,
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
}

impl Drop for Studio {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

pub async fn studio() -> Result<Studio, Box<dyn Error>> {
    let database = TestDb::new().await?;
    let scratch = std::env::temp_dir().join(format!("models-{}", Uuid::now_v7().simple()));
    let root = scratch.join("models");
    std::fs::create_dir_all(&root)?;
    let config = format!(
        "root = {root:?}\nclaim = \"researcher-models\"\nnamespace = \"{NAMESPACE}\"\nengine_image = \"vllm/vllm-openai:v0.10.1\"\ncopy_image = \"busybox:1.36\"\nquota_gib = 2\nmax_model_gib = 1\nshare_gib = 40\nhub_url = \"http://127.0.0.1:9/\"\n\n[[publish]]\ntier = \"researcher\"\nnode = \"worker-1\"\nclaim = \"finetune-models\"\n",
        root = root.display().to_string()
    );
    let config: ModelsConfig = toml::from_str(&config)?;
    let settings = Settings::try_from(config)?;
    let secrets: Arc<dyn SecretSource> = Arc::new(
        SealedSecrets::open(database.db().pool().clone(), &scratch.join("secrets.key")).await?,
    );
    let compute = Arc::new(InMemoryCompute::new([Namespace::new(NAMESPACE)?]));
    let bookings = Arc::new(Booked::default());
    let shared = Arc::new(Shared::default());
    let plugin = Models::new(
        settings,
        ModelsParts {
            compute: compute.clone(),
            bookings: bookings.clone(),
            secrets,
            inference: shared.clone(),
        },
    )?;
    let engines = plugin.engines(database.db().pool().clone());
    let clock = Arc::new(ManualClock::starting_at(
        OffsetDateTime::from_unix_timestamp(MONDAY_NINE_AM)?,
    ));
    let shared_clock: Arc<dyn Clock> = clock.clone();
    let state = PluginState::new(database.db().clone(), EventBus::new([]), shared_clock);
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
    let app = Router::new().nest("/api/models", routes.with_state(state.clone()));
    Ok(Studio {
        clock,
        compute,
        bookings,
        shared,
        engines,
        state,
        scratch,
        app,
        database,
    })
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

pub fn expect(answer: &Answer, status: StatusCode) -> TestResult {
    if answer.status == status {
        Ok(())
    } else {
        Err(format!("expected {status}, got {}: {}", answer.status, answer.body).into())
    }
}

pub fn text(value: &Value) -> Result<String, Box<dyn Error>> {
    value
        .as_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| format!("expected text, got {value}").into())
}

pub fn upload_draft(name: &str) -> Value {
    json!({
        "name": name,
        "source": "upload",
        "files": [
            { "path": "config.json", "bytes": CONFIG.len() },
            { "path": "tokenizer.json", "bytes": TOKENIZER.len() },
            { "path": "model.safetensors", "bytes": WEIGHTS.len() }
        ]
    })
}

impl Studio {
    pub fn pool(&self) -> &PgPool {
        self.database.db().pool()
    }

    pub fn now(&self) -> OffsetDateTime {
        self.clock.now()
    }

    pub async fn researcher(&self) -> Result<Person, Box<dyn Error>> {
        self.person(&[OWN]).await
    }

    pub async fn admin(&self) -> Result<Person, Box<dyn Error>> {
        self.person(&[OWN, REVIEW]).await
    }

    pub async fn person(&self, permissions: &[Permission]) -> Result<Person, Box<dyn Error>> {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, $2)")
            .bind(id)
            .bind("Fixture researcher")
            .execute(self.pool())
            .await?;
        Ok(Person {
            caller: Caller::new(UserId::from_uuid(id), permissions.iter().copied()),
            id,
        })
    }

    pub fn book(&self, person: &Person, memory_gib: u32) -> Result<Uuid, Box<dyn Error>> {
        let id = Uuid::now_v7();
        let now = self.now();
        self.bookings
            .bookings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Booking {
                id,
                holder: person.caller.user(),
                starts_at: now - Duration::minutes(5),
                ends_at: now + Duration::hours(2),
                slice: "R1".to_owned(),
                node: NodeName::new("gpu-node-1")?,
                resource: ResourceName::new("nvidia.com/mig-3g.40gb")?,
                memory_gib: NonZeroU32::new(memory_gib).ok_or("memory must not be zero")?,
            });
        Ok(id)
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
            .uri(format!("/api/models{path}"))
            .extension(person.caller.clone());
        let request = match body {
            Some(body) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(body)?))?,
            None => builder.body(Body::empty())?,
        };
        self.answer(request).await
    }

    pub async fn put_part(
        &self,
        person: &Person,
        model: &str,
        path: &str,
        offset: usize,
        content: &[u8],
    ) -> Result<Answer, Box<dyn Error>> {
        let request = Request::builder()
            .method(Method::PUT)
            .uri(format!(
                "/api/models/models/{model}/files/{path}?offset={offset}"
            ))
            .extension(person.caller.clone())
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(Body::from(content.to_vec()))?;
        self.answer(request).await
    }

    async fn answer(&self, request: Request) -> Result<Answer, Box<dyn Error>> {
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

    pub async fn uploaded(&self, person: &Person, name: &str) -> Result<String, Box<dyn Error>> {
        let created = self
            .send(person, Method::POST, "/models", Some(&upload_draft(name)))
            .await?;
        expect(&created, StatusCode::CREATED)?;
        let model = text(&created.body["id"])?;
        for (path, content) in [
            ("config.json", CONFIG),
            ("tokenizer.json", TOKENIZER),
            ("model.safetensors", WEIGHTS),
        ] {
            expect(
                &self.put_part(person, &model, path, 0, content).await?,
                StatusCode::OK,
            )?;
        }
        expect(
            &self
                .send(
                    person,
                    Method::POST,
                    &format!("/models/{model}/finish"),
                    None,
                )
                .await?,
            StatusCode::NO_CONTENT,
        )?;
        Ok(model)
    }

    pub async fn detail(&self, person: &Person, model: &str) -> Result<Value, Box<dyn Error>> {
        let answer = self
            .send(person, Method::GET, &format!("/models/{model}"), None)
            .await?;
        expect(&answer, StatusCode::OK)?;
        Ok(answer.body)
    }
}

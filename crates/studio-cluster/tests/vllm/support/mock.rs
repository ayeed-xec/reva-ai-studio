use std::collections::{HashMap, HashSet};
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::stream::{self, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{Notify, mpsc};

use super::TestResult;
use super::answers::{FrameStream, first_token, released, replay, scripted};
use super::frames::{Frames, Shape};

pub struct MockTier {
    pub key: &'static str,
    pub chat_models: Vec<&'static str>,
    pub embedding_models: Vec<&'static str>,
    pub embeddings_published: bool,
    pub missing_model: MissingModel,
}

#[derive(Debug, Clone, Copy)]
pub enum MissingModel {
    EngineNotFound,
    RouterBadRequest,
}

pub enum Next {
    HoldHeaders(Duration),
    HoldFirstToken(Duration),
    StallAfterFirstToken,
    BreakAfterFirstToken,
    Released(mpsc::UnboundedReceiver<String>),
    Replay(&'static str),
    Refuse(StatusCode, &'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub path: String,
    pub authorization: Option<String>,
    pub user_id: Option<String>,
}

pub struct MockRouter {
    base: String,
    state: Arc<Shared>,
}

struct Shared {
    tiers: HashMap<&'static str, MockTier>,
    pace: Mutex<Duration>,
    next: Mutex<Option<Next>>,
    seen: Mutex<Vec<Seen>>,
    chats: Mutex<Vec<String>>,
    peers: Mutex<HashSet<SocketAddr>>,
    closed: Notify,
}

impl MockRouter {
    pub async fn start(
        tiers: impl IntoIterator<Item = (&'static str, MockTier)>,
    ) -> TestResult<Self> {
        Self::serve(TcpListener::bind("localhost:0").await?, tiers)
    }

    pub async fn start_on(
        port: u16,
        tiers: impl IntoIterator<Item = (&'static str, MockTier)>,
    ) -> TestResult<Self> {
        Self::serve(TcpListener::bind(("localhost", port)).await?, tiers)
    }

    fn serve(
        listener: TcpListener,
        tiers: impl IntoIterator<Item = (&'static str, MockTier)>,
    ) -> TestResult<Self> {
        let base = format!("http://localhost:{}", listener.local_addr()?.port());
        let state = Arc::new(Shared {
            tiers: tiers.into_iter().collect(),
            pace: Mutex::new(Duration::ZERO),
            next: Mutex::new(None),
            seen: Mutex::new(Vec::new()),
            chats: Mutex::new(Vec::new()),
            peers: Mutex::new(HashSet::new()),
            closed: Notify::new(),
        });
        let app = Router::new()
            .route("/{tier}/v1/models", get(models))
            .route("/{tier}/v1/chat/completions", post(chat))
            .route("/{tier}/v1/completions", post(completions))
            .route("/{tier}/v1/embeddings", post(embeddings))
            .with_state(Arc::clone(&state));
        let service = app.into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, service).await });
        Ok(Self { base, state })
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn pace_tokens(&self, interval: Duration) {
        *lock(&self.state.pace) = interval;
    }

    pub fn next_answer(&self, next: Next) {
        *lock(&self.state.next) = Some(next);
    }

    pub fn seen(&self) -> Vec<Seen> {
        lock(&self.state.seen).clone()
    }

    pub fn chat_bodies(&self) -> Vec<String> {
        lock(&self.state.chats).clone()
    }

    pub fn requests_to(&self, suffix: &str) -> usize {
        self.seen()
            .iter()
            .filter(|seen| seen.path.ends_with(suffix))
            .count()
    }

    pub fn connections(&self) -> usize {
        lock(&self.state.peers).len()
    }

    pub async fn answer_closed(&self) {
        self.state.closed.notified().await;
    }
}

impl Shared {
    fn admit(
        &self,
        peer: SocketAddr,
        tier: &str,
        uri: &Uri,
        headers: &HeaderMap,
    ) -> Result<&MockTier, Response> {
        lock(&self.peers).insert(peer);
        let authorization = headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        lock(&self.seen).push(Seen {
            path: uri.path().to_owned(),
            authorization: authorization.clone(),
            user_id: headers
                .get("x-user-id")
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned),
        });
        let tier = self
            .tiers
            .get(tier)
            .ok_or_else(|| StatusCode::NOT_FOUND.into_response())?;
        if authorization.as_deref() == Some(format!("Bearer {}", tier.key).as_str()) {
            Ok(tier)
        } else {
            Err(refuse(StatusCode::UNAUTHORIZED, "Invalid API key"))
        }
    }
}

impl MissingModel {
    fn answer(self, model: &str) -> Response {
        match self {
            Self::EngineNotFound => (
                StatusCode::NOT_FOUND,
                Json(json!({
                    "error": {
                        "message": format!("The model `{model}` does not exist."),
                        "type": "NotFoundError",
                        "param": null,
                        "code": 404
                    }
                })),
            )
                .into_response(),
            Self::RouterBadRequest => (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "error": format!("Model {model} not found or vLLM engine is sleeping.")
                })),
            )
                .into_response(),
        }
    }
}

async fn models(
    State(state): State<Arc<Shared>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(tier): Path<String>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let tier = match state.admit(peer, &tier, &uri, &headers) {
        Ok(tier) => tier,
        Err(refused) => return refused,
    };
    let data: Vec<Value> = tier
        .chat_models
        .iter()
        .chain(&tier.embedding_models)
        .map(|id| {
            json!({
                "id": id,
                "object": "model",
                "created": 1_764_662_400,
                "owned_by": "vllm",
                "root": id,
                "parent": null,
                "max_model_len": 8192,
                "permission": []
            })
        })
        .collect();
    Json(json!({ "object": "list", "data": data })).into_response()
}

async fn chat(
    State(state): State<Arc<Shared>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(tier): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Response {
    let Ok(parsed) = serde_json::from_str::<Value>(&body) else {
        return refuse(StatusCode::BAD_REQUEST, "the chat body is not JSON");
    };
    lock(&state.chats).push(body);
    answer(&state, peer, &tier, &uri, &headers, &parsed, Shape::Chat).await
}

async fn completions(
    State(state): State<Arc<Shared>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(tier): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    answer(
        &state,
        peer,
        &tier,
        &uri,
        &headers,
        &body,
        Shape::Completion,
    )
    .await
}

async fn answer(
    state: &Arc<Shared>,
    peer: SocketAddr,
    tier: &str,
    uri: &Uri,
    headers: &HeaderMap,
    body: &Value,
    shape: Shape,
) -> Response {
    let tier = match state.admit(peer, tier, uri, headers) {
        Ok(tier) => tier,
        Err(refused) => return refused,
    };
    if body["stream"] != json!(true) || body["stream_options"]["include_usage"] != json!(true) {
        return refuse(
            StatusCode::BAD_REQUEST,
            "the fixture router answers only streamed requests that ask for usage",
        );
    }
    let model = body["model"].as_str().unwrap_or_default();
    if !tier.chat_models.contains(&model) {
        return tier.missing_model.answer(model);
    }
    let frames = Frames::new(shape, model);
    let prompt_tokens = prompt_words(body);
    let max_tokens = body["max_tokens"]
        .as_u64()
        .and_then(|max| usize::try_from(max).ok())
        .unwrap_or(16);
    let pace = *lock(&state.pace);
    let next = lock(&state.next).take();
    let answer = match next {
        None => scripted(&frames, pace, prompt_tokens, max_tokens),
        Some(Next::HoldHeaders(wait)) => {
            tokio::time::sleep(wait).await;
            scripted(&frames, pace, prompt_tokens, max_tokens)
        }
        Some(Next::HoldFirstToken(wait)) => stream::once(tokio::time::sleep(wait))
            .flat_map(move |()| scripted(&frames, pace, prompt_tokens, max_tokens))
            .boxed(),
        Some(Next::StallAfterFirstToken) => first_token(&frames).chain(stream::pending()).boxed(),
        Some(Next::BreakAfterFirstToken) => first_token(&frames)
            .chain(stream::once(async {
                tokio::time::sleep(Duration::from_millis(50)).await;
                Err(io::Error::other("the engine went away"))
            }))
            .boxed(),
        Some(Next::Released(receiver)) => released(frames, receiver, prompt_tokens),
        Some(Next::Replay(recorded)) => replay(recorded),
        Some(Next::Refuse(status, message)) => return refuse(status, message),
    };
    streamed(state, answer)
}

async fn embeddings(
    State(state): State<Arc<Shared>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(tier): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let tier = match state.admit(peer, &tier, &uri, &headers) {
        Ok(tier) => tier,
        Err(refused) => return refused,
    };
    if !tier.embeddings_published {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "detail": "Not Found" })),
        )
            .into_response();
    }
    let model = body["model"].as_str().unwrap_or_default();
    if !tier.embedding_models.contains(&model) {
        return tier.missing_model.answer(model);
    }
    let inputs = body["input"].as_array().cloned().unwrap_or_default();
    let input_words: usize = inputs
        .iter()
        .filter_map(Value::as_str)
        .map(|input| input.split_whitespace().count())
        .sum();
    let data: Vec<Value> = inputs
        .iter()
        .enumerate()
        .rev()
        .map(|(index, input)| {
            let length = input.as_str().map_or(0, str::len);
            let scale = f32::from(u16::try_from(length).unwrap_or(u16::MAX)) / 100.0;
            json!({
                "object": "embedding",
                "index": index,
                "embedding": [scale, 0.5, 0.25, 0.125]
            })
        })
        .collect();
    Json(json!({
        "object": "list",
        "model": model,
        "data": data,
        "usage": { "prompt_tokens": input_words, "total_tokens": input_words }
    }))
    .into_response()
}

fn streamed(state: &Arc<Shared>, frames: FrameStream) -> Response {
    let open = OpenAnswer(Arc::clone(state));
    let body = stream::unfold((frames, open), |(mut frames, open)| async move {
        let frame = frames.next().await?;
        Some((frame, (frames, open)))
    });
    (
        [(CONTENT_TYPE, "text/event-stream")],
        Body::from_stream(body),
    )
        .into_response()
}

struct OpenAnswer(Arc<Shared>);

impl Drop for OpenAnswer {
    fn drop(&mut self) {
        self.0.closed.notify_one();
    }
}

fn refuse(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({
            "error": { "message": message, "type": "BadRequestError", "code": status.as_u16() }
        })),
    )
        .into_response()
}

fn prompt_words(body: &Value) -> u32 {
    let text = match body["messages"].as_array() {
        Some(messages) => messages
            .iter()
            .filter_map(|message| message["content"].as_str())
            .collect::<Vec<_>>()
            .join(" "),
        None => body["prompt"].as_str().unwrap_or_default().to_owned(),
    };
    u32::try_from(text.split_whitespace().count()).unwrap_or(u32::MAX)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

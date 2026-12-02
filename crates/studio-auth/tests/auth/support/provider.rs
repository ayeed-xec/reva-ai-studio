use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use std::collections::HashMap;
use tokio::net::TcpListener;
use tokio::sync::Mutex;

use super::TestResult;

pub const REJECTED_CODE: &str = "fixture-rejected-code";

pub struct FakeProvider {
    pub issuer: String,
    pub base: String,
    state: Arc<ProviderState>,
}

struct ProviderState {
    published_issuer: Mutex<String>,
    base: String,
    id_token: String,
    key_fetches: AtomicUsize,
    token_requests: Mutex<Vec<HashMap<String, String>>>,
}

impl FakeProvider {
    pub async fn start(id_token: String) -> TestResult<Self> {
        let listener = TcpListener::bind("localhost:0").await?;
        let base = format!("http://localhost:{}", listener.local_addr()?.port());
        let issuer = format!("{base}/fixture-tenant/v2.0");
        let state = Arc::new(ProviderState {
            published_issuer: Mutex::new(issuer.clone()),
            base: base.clone(),
            id_token,
            key_fetches: AtomicUsize::new(0),
            token_requests: Mutex::new(Vec::new()),
        });
        let app = Router::new()
            .route(
                "/fixture-tenant/v2.0/.well-known/openid-configuration",
                get(discovery),
            )
            .route("/keys", get(keys))
            .route("/token", post(token))
            .with_state(Arc::clone(&state));
        tokio::spawn(async move { axum::serve(listener, app).await });
        Ok(Self {
            issuer,
            base,
            state,
        })
    }

    pub async fn publish_issuer(&self, issuer: &str) {
        *self.state.published_issuer.lock().await = issuer.to_owned();
    }

    pub fn key_fetches(&self) -> usize {
        self.state.key_fetches.load(Ordering::SeqCst)
    }

    pub async fn token_requests(&self) -> Vec<HashMap<String, String>> {
        self.state.token_requests.lock().await.clone()
    }
}

pub fn http_client() -> TestResult<reqwest::Client> {
    Ok(reqwest::Client::builder().no_proxy().build()?)
}

async fn discovery(State(state): State<Arc<ProviderState>>) -> Json<Value> {
    let base = &state.base;
    Json(json!({
        "issuer": *state.published_issuer.lock().await,
        "authorization_endpoint": format!("{base}/authorize"),
        "token_endpoint": format!("{base}/token"),
        "jwks_uri": format!("{base}/keys"),
    }))
}

async fn keys(State(state): State<Arc<ProviderState>>) -> &'static str {
    state.key_fetches.fetch_add(1, Ordering::SeqCst);
    include_str!("../../fixtures/entra/jwks.json")
}

async fn token(
    State(state): State<Arc<ProviderState>>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let rejected = form.get("code").is_some_and(|code| code == REJECTED_CODE);
    state.token_requests.lock().await.push(form);
    if rejected {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_grant" })),
        )
            .into_response();
    }
    Json(json!({ "id_token": state.id_token, "token_type": "Bearer" })).into_response()
}

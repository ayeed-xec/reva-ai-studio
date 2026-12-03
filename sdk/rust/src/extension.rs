use std::fmt::Display;
use std::future::Future;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::{FromRef, FromRequestParts};
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;
use tokio::net::TcpListener;

use crate::client::{HostClient, HostError};
use crate::manifest::{Manifest, path_matches};
use crate::token::{RequestContext, SeenTokens, TokenRejection, TokenVerifier};
use crate::webhook::{
    Delivery, SIGNATURE_HEADER, TIMESTAMP_HEADER, WebhookReceiver, WebhookRejection,
};

const KEY_REFRESH: Duration = Duration::from_secs(60);

#[derive(Debug, thiserror::Error)]
pub enum ExtensionError {
    #[error(
        "set {0} before starting the extension; the admin console shows it when an installation is approved"
    )]
    MissingVariable(&'static str),
    #[error("base_url {0} in the manifest has no port to listen on")]
    NoPort(String),
    #[error(transparent)]
    Host(#[from] HostError),
    #[error("the extension could not serve on {address}: {source}")]
    Serve {
        address: SocketAddr,
        source: std::io::Error,
    },
}

#[derive(Debug)]
pub enum Refusal {
    NotDeclared,
    Token(TokenRejection),
    Permission(String),
    Webhook(WebhookRejection),
    NotSubscribed(String),
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            Self::NotDeclared => (
                StatusCode::NOT_FOUND,
                "not_found",
                "This extension has no such page.".to_owned(),
            ),
            Self::Token(rejection) => (
                StatusCode::UNAUTHORIZED,
                "invalid_request_token",
                format!(
                    "The request token was refused ({}). Send the request through the host.",
                    rejection.code()
                ),
            ),
            Self::Permission(permission) => (
                StatusCode::FORBIDDEN,
                "permission_required",
                format!("This needs the {permission} permission."),
            ),
            Self::Webhook(WebhookRejection::MalformedBody) => (
                StatusCode::BAD_REQUEST,
                "malformed_body",
                "The delivery is not an event envelope.".to_owned(),
            ),
            Self::Webhook(rejection) => (
                StatusCode::UNAUTHORIZED,
                "invalid_webhook_signature",
                format!("The delivery was refused ({}).", rejection.code()),
            ),
            Self::NotSubscribed(event_type) => (
                StatusCode::NOT_FOUND,
                "not_subscribed",
                format!("This path does not handle {event_type}."),
            ),
        };
        (status, Json(json!({ "code": code, "message": message }))).into_response()
    }
}

struct Keys {
    verifier: Arc<TokenVerifier>,
    fetched_at: Instant,
}

pub struct Extension {
    manifest: Manifest,
    host: HostClient,
    receiver: WebhookReceiver,
    seen: SeenTokens,
    keys: Mutex<Option<Keys>>,
}

impl Extension {
    pub fn new(
        manifest: Manifest,
        host_url: &str,
        installation_token: &str,
        webhook_secret: &str,
    ) -> Result<Self, ExtensionError> {
        Ok(Self {
            manifest,
            host: HostClient::new(host_url, installation_token)?,
            receiver: WebhookReceiver::new(webhook_secret),
            seen: SeenTokens::new(),
            keys: Mutex::new(None),
        })
    }

    pub fn from_environment(manifest: Manifest) -> Result<Self, ExtensionError> {
        let variable = |name: &'static str| {
            std::env::var(name)
                .ok()
                .filter(|value| !value.is_empty())
                .ok_or(ExtensionError::MissingVariable(name))
        };
        Self::new(
            manifest,
            &variable("STUDIO_HOST_URL")?,
            &variable("STUDIO_INSTALLATION_TOKEN")?,
            &variable("STUDIO_WEBHOOK_SECRET")?,
        )
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn host(&self) -> &HostClient {
        &self.host
    }

    pub async fn authorize(
        &self,
        method: &str,
        path: &str,
        headers: &HeaderMap,
    ) -> Result<RequestContext, Refusal> {
        let permission = self
            .manifest
            .permission_for(method, path)
            .ok_or(Refusal::NotDeclared)?;
        let token = headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or(Refusal::Token(TokenRejection::Malformed))?;
        let now = now_seconds();
        let context = self
            .verify(token.trim(), now)
            .await
            .map_err(Refusal::Token)?;
        self.seen.claim(&context, now).map_err(Refusal::Token)?;
        if context.holds(permission) {
            Ok(context)
        } else {
            Err(Refusal::Permission(permission.to_owned()))
        }
    }

    pub async fn receive<Handle, Handled, Failure>(
        &self,
        path: &str,
        headers: &HeaderMap,
        body: &[u8],
        handle: Handle,
    ) -> Response
    where
        Handle: FnOnce(Delivery) -> Handled,
        Handled: Future<Output = Result<(), Failure>>,
        Failure: Display,
    {
        let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
        let delivery = match self.receiver.verify(
            header(TIMESTAMP_HEADER),
            header(SIGNATURE_HEADER),
            body,
            now_seconds(),
        ) {
            Ok(delivery) => delivery,
            Err(WebhookRejection::Replayed) => {
                return Json(json!({ "received": "already handled" })).into_response();
            }
            Err(rejection) => return Refusal::Webhook(rejection).into_response(),
        };
        if !self.subscribes(path, &delivery.event_type) {
            self.receiver.release(&delivery);
            return Refusal::NotSubscribed(delivery.event_type).into_response();
        }
        let handled = delivery.clone();
        match handle(delivery).await {
            Ok(()) => {
                self.receiver.mark_handled(&handled);
                Json(json!({ "received": handled.id })).into_response()
            }
            Err(failure) => {
                self.receiver.release(&handled);
                eprintln!(
                    "{} could not handle {}: {failure}",
                    self.manifest.id, handled.id
                );
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({
                        "code": "delivery_failed",
                        "message": "The extension could not handle this delivery yet; send it again later.",
                    })),
                )
                    .into_response()
            }
        }
    }

    fn subscribes(&self, path: &str, event_type: &str) -> bool {
        let events = self
            .manifest
            .events
            .iter()
            .any(|event| event.event == event_type && path_matches(&event.path, path));
        let schedules = self.manifest.schedules.iter().any(|schedule| {
            event_type.strip_prefix("schedule.") == Some(schedule.name.as_str())
                && path_matches(&schedule.path, path)
        });
        events || schedules
    }

    async fn verify(&self, token: &str, now: i64) -> Result<RequestContext, TokenRejection> {
        let current = self
            .keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|keys| (Arc::clone(&keys.verifier), keys.fetched_at));
        if let Some((verifier, fetched_at)) = current {
            match verifier.verify(token, now) {
                Err(TokenRejection::UnknownKey) if fetched_at.elapsed() >= KEY_REFRESH => {}
                verified => return verified,
            }
        }
        self.refresh_keys().await?.verify(token, now)
    }

    async fn refresh_keys(&self) -> Result<Arc<TokenVerifier>, TokenRejection> {
        let key_set = self
            .host
            .get_signing_keys()
            .await
            .map_err(|_| TokenRejection::UnknownKey)?;
        let verifier = Arc::new(TokenVerifier::new(
            self.host.host_url(),
            self.manifest.id.clone(),
            self.manifest.permissions.iter().cloned(),
            &key_set,
        ));
        *self.keys.lock().unwrap_or_else(PoisonError::into_inner) = Some(Keys {
            verifier: Arc::clone(&verifier),
            fetched_at: Instant::now(),
        });
        Ok(verifier)
    }
}

fn listen_address(manifest: &Manifest) -> Result<SocketAddr, ExtensionError> {
    reqwest::Url::parse(&manifest.base_url)
        .ok()
        .and_then(|url| url.port_or_known_default())
        .map(|port| SocketAddr::from(([127, 0, 0, 1], port)))
        .ok_or_else(|| ExtensionError::NoPort(manifest.base_url.clone()))
}

pub fn routes(manifest: &Manifest, app: Option<Router>) -> Router {
    let published = manifest.clone();
    let plugin_json =
        Router::new().route("/plugin.json", get(move || async move { Json(published) }));
    match app {
        Some(app) => app
            .route(
                "/healthz",
                get(|| async { Json(json!({ "status": "ok" })) }),
            )
            .merge(plugin_json),
        None => plugin_json,
    }
}

pub async fn run(
    manifest: Manifest,
    app: impl FnOnce(Arc<Extension>) -> Router,
) -> Result<(), ExtensionError> {
    let address = listen_address(&manifest)?;
    let router = match Extension::from_environment(manifest.clone()) {
        Ok(extension) => {
            println!("{} is listening on http://{address}", manifest.name);
            routes(&manifest, Some(app(Arc::new(extension))))
        }
        Err(ExtensionError::MissingVariable(name)) => {
            println!(
                "{} is waiting for approval: {name} is not set. Install {}/plugin.json from the admin console, approve it, put the credentials in the environment and restart.",
                manifest.name, manifest.base_url
            );
            routes(&manifest, None)
        }
        Err(error) => return Err(error),
    };
    let served = async { axum::serve(TcpListener::bind(address).await?, router).await };
    served
        .await
        .map_err(|source| ExtensionError::Serve { address, source })
}

pub struct Caller(pub RequestContext);

impl<S> FromRequestParts<S> for Caller
where
    Arc<Extension>: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = Refusal;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Refusal> {
        Arc::<Extension>::from_ref(state)
            .authorize(parts.method.as_str(), parts.uri.path(), &parts.headers)
            .await
            .map(Caller)
    }
}

fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
        .unwrap_or_default()
}

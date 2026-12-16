use std::sync::Arc;
use std::time::Duration;

use axum::Extension;
use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::{AUTHORIZATION, HOST, SEC_WEBSOCKET_PROTOCOL, UPGRADE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::MethodFilter;
use futures::{SinkExt, StreamExt};
use studio_plugin::{Caller, PluginState, Problem};
use studio_ports::value::SecretText;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite};
use url::Url;

use crate::Shared;
use crate::error::NotebookError;
use crate::hub::{Hub, hub_name};
use crate::paths::owned_server_path;

pub(crate) const METHODS: MethodFilter = MethodFilter::GET
    .or(MethodFilter::POST)
    .or(MethodFilter::PUT)
    .or(MethodFilter::PATCH)
    .or(MethodFilter::DELETE)
    .or(MethodFilter::OPTIONS);
const SOCKET_CONNECT_LIMIT: Duration = Duration::from_secs(10);
const HOP_BY_HOP: [&str; 9] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "proxy-connection",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];
const NEVER_FORWARDED: [&str; 4] = ["host", "cookie", "authorization", "origin"];
const NEVER_RETURNED: [&str; 2] = ["set-cookie", "www-authenticate"];

type ServerSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub(crate) async fn forward(
    Extension(shared): Extension<Arc<Shared>>,
    State(state): State<PluginState>,
    caller: Caller,
    request: Request,
) -> Response {
    match studio_auth::service::is_turned_off(state.db.pool(), caller.user().as_uuid()).await {
        Ok(false) => {}
        Ok(true) | Err(_) => return Problem::from(NotebookError::NotYours).into_response(),
    }
    match open(&shared, &caller, request).await {
        Ok(response) => response,
        Err(error) => Problem::from(error).into_response(),
    }
}

async fn open(
    shared: &Shared,
    caller: &Caller,
    request: Request,
) -> Result<Response, NotebookError> {
    let hub = shared.hub.as_ref().ok_or(NotebookError::NoServer)?;
    let host = request
        .headers()
        .get(HOST)
        .and_then(|value| value.to_str().ok());
    if !hub.serves(host) {
        return Err(NotebookError::NotHere);
    }
    let owner = hub_name(caller.user())?;
    let relative =
        owned_server_path(request.uri().path(), &owner).ok_or(NotebookError::NotYours)?;
    let mut target = hub.base.join(relative).map_err(upstream)?;
    target.set_query(request.uri().query());
    let secret = hub.secret(&owner).await?;
    let (mut parts, body) = request.into_parts();
    if wants_socket(&parts.headers) {
        return match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
            Ok(upgrade) => socket(upgrade, &parts.headers, target, &secret).await,
            Err(rejection) => Ok(rejection.into_response()),
        };
    }
    relay(hub, parts, body, target, &secret).await
}

fn wants_socket(headers: &HeaderMap) -> bool {
    headers
        .get(UPGRADE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("websocket"))
}

pub(crate) fn authorization(secret: &SecretText) -> Result<HeaderValue, NotebookError> {
    let mut value = HeaderValue::from_str(&format!("token {}", secret.expose()))
        .map_err(|_| NotebookError::Upstream("the notebook token cannot be sent".to_owned()))?;
    value.set_sensitive(true);
    Ok(value)
}

fn forwarded(headers: &HeaderMap, secret: &SecretText) -> Result<HeaderMap, NotebookError> {
    let mut kept: HeaderMap = headers
        .iter()
        .filter(|(name, _)| {
            !HOP_BY_HOP.contains(&name.as_str()) && !NEVER_FORWARDED.contains(&name.as_str())
        })
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    kept.insert(AUTHORIZATION, authorization(secret)?);
    Ok(kept)
}

fn returned(headers: &HeaderMap, secret: &SecretText) -> HeaderMap {
    headers
        .iter()
        .filter(|(name, value)| {
            !HOP_BY_HOP.contains(&name.as_str())
                && !NEVER_RETURNED.contains(&name.as_str())
                && !value
                    .to_str()
                    .is_ok_and(|text| text.contains(secret.expose()))
        })
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

async fn relay(
    hub: &Hub,
    parts: Parts,
    body: Body,
    target: Url,
    secret: &SecretText,
) -> Result<Response, NotebookError> {
    let answer = hub
        .http
        .request(parts.method, target)
        .headers(forwarded(&parts.headers, secret)?)
        .body(reqwest::Body::wrap_stream(body.into_data_stream()))
        .send()
        .await
        .map_err(upstream)?;
    let status = answer.status();
    let headers = returned(answer.headers(), secret);
    let mut response = Response::new(Body::from_stream(answer.bytes_stream()));
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    Ok(response)
}

async fn socket(
    upgrade: WebSocketUpgrade,
    headers: &HeaderMap,
    mut target: Url,
    secret: &SecretText,
) -> Result<Response, NotebookError> {
    let scheme = if target.scheme() == "https" {
        "wss"
    } else {
        "ws"
    };
    target.set_scheme(scheme).map_err(|()| {
        NotebookError::Upstream(format!("{target} cannot carry a live connection"))
    })?;
    let mut request = target.as_str().into_client_request().map_err(upstream)?;
    request
        .headers_mut()
        .insert(AUTHORIZATION, authorization(secret)?);
    if let Some(protocols) = headers.get(SEC_WEBSOCKET_PROTOCOL) {
        request
            .headers_mut()
            .insert(SEC_WEBSOCKET_PROTOCOL, protocols.clone());
    }
    let (server, reply) = tokio::time::timeout(SOCKET_CONNECT_LIMIT, connect_async(request))
        .await
        .map_err(|_| {
            NotebookError::Upstream(format!(
                "no live connection within {} s",
                SOCKET_CONNECT_LIMIT.as_secs()
            ))
        })?
        .map_err(upstream)?;
    let chosen = reply
        .headers()
        .get(SEC_WEBSOCKET_PROTOCOL)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let upgrade = match chosen {
        Some(protocol) => upgrade.protocols([protocol]),
        None => upgrade,
    };
    Ok(upgrade.on_upgrade(move |browser| pipe(browser, server)))
}

async fn pipe(browser: WebSocket, server: ServerSocket) {
    let (mut to_browser, mut from_browser) = browser.split();
    let (mut to_server, mut from_server) = server.split();
    let upward = async {
        while let Some(Ok(message)) = from_browser.next().await {
            let Some(message) = toward_server(message) else {
                break;
            };
            if to_server.send(message).await.is_err() {
                break;
            }
        }
    };
    let downward = async {
        while let Some(Ok(message)) = from_server.next().await {
            let Some(message) = toward_browser(message) else {
                break;
            };
            if to_browser.send(message).await.is_err() {
                break;
            }
        }
    };
    tokio::select! {
        () = upward => {}
        () = downward => {}
    }
}

fn toward_server(message: Message) -> Option<tungstenite::Message> {
    match message {
        Message::Text(text) => Some(tungstenite::Message::Text(text.as_str().into())),
        Message::Binary(bytes) => Some(tungstenite::Message::Binary(bytes)),
        Message::Ping(bytes) => Some(tungstenite::Message::Ping(bytes)),
        Message::Pong(bytes) => Some(tungstenite::Message::Pong(bytes)),
        Message::Close(_) => None,
    }
}

fn toward_browser(message: tungstenite::Message) -> Option<Message> {
    match message {
        tungstenite::Message::Text(text) => Some(Message::Text(text.as_str().into())),
        tungstenite::Message::Binary(bytes) => Some(Message::Binary(bytes)),
        tungstenite::Message::Ping(bytes) => Some(Message::Ping(bytes)),
        tungstenite::Message::Pong(bytes) => Some(Message::Pong(bytes)),
        tungstenite::Message::Close(_) | tungstenite::Message::Frame(_) => None,
    }
}

fn upstream(error: impl std::fmt::Display) -> NotebookError {
    NotebookError::Upstream(error.to_string())
}

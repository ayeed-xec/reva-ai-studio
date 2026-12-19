mod reply;
mod request;

use std::convert::Infallible;
use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, post};
use axum::{Extension, Json};
use serde::Serialize;
use studio_plugin::{Caller, PluginState};

use self::request::MessagesBody;
use crate::domain::conversation_tokens;
use crate::error::AnthropicError;
use crate::gateway::Gateway;
use crate::openai::{credentials, unreadable};
use crate::service;
use crate::tools::{Limits, MAX_BODY_BYTES};

const QUEUE_WAIT_HEADER: HeaderName = HeaderName::from_static("x-studio-queue-wait-ms");
const GRANTED_HEADER: HeaderName = HeaderName::from_static("x-studio-max-tokens");

#[derive(Serialize)]
pub struct Counted {
    input_tokens: u32,
}

pub fn messages_route(gateway: Extension<Arc<Gateway>>) -> MethodRouter<PluginState> {
    post(messages)
        .layer::<_, Infallible>(gateway)
        .layer::<_, Infallible>(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

pub fn count_route() -> MethodRouter<PluginState> {
    post(count_tokens).layer::<_, Infallible>(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

async fn messages(
    Extension(gateway): Extension<Arc<Gateway>>,
    State(state): State<PluginState>,
    caller: Caller,
    headers: HeaderMap,
    body: Result<Json<MessagesBody>, JsonRejection>,
) -> Result<Response, AnthropicError> {
    let Json(body) = body.map_err(|rejection| unreadable(&rejection))?;
    let (question, stream) = request::question(body, Limits::of(&state)).await?;
    let stops = question.shaping.sampling.stop.clone();
    let answer =
        service::answer(&gateway, &state, &caller, credentials(&headers), question).await?;
    let queue_wait = HeaderValue::from(
        u64::try_from(answer.tokens.queue_wait().as_millis()).unwrap_or(u64::MAX),
    );
    let granted = HeaderValue::from(answer.granted.get());
    let mut response = if stream {
        reply::streamed(answer, stops)
    } else {
        reply::collected(answer, &stops).await?
    };
    response.headers_mut().insert(QUEUE_WAIT_HEADER, queue_wait);
    response.headers_mut().insert(GRANTED_HEADER, granted);
    Ok(response)
}

async fn count_tokens(
    State(state): State<PluginState>,
    body: Result<Json<MessagesBody>, JsonRejection>,
) -> Result<Response, AnthropicError> {
    let Json(body) = body.map_err(|rejection| unreadable(&rejection))?;
    let (question, _) = request::question(body, Limits::of(&state)).await?;
    let input_tokens =
        conversation_tokens(&question.messages).saturating_add(question.tools.estimated());
    Ok(Json(Counted { input_tokens }).into_response())
}

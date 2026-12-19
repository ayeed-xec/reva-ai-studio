use axum::Json;
use axum::extract::{OriginalUri, Request};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use studio_plugin::{Caller, Permission};

use crate::error::ServerError;

const ANTHROPIC_PATH: &str = "/api/gateway/v1/messages";

pub(crate) async fn authorize(
    permission: Permission,
    request: Request,
    next: Next,
) -> Result<Response, Response> {
    let refused = match request.extensions().get::<Caller>() {
        None => ServerError::SignInRequired,
        Some(caller) if !caller.holds(permission) => ServerError::Forbidden(permission),
        Some(_) => return Ok(next.run(request).await),
    };
    let path = request
        .extensions()
        .get::<OriginalUri>()
        .map_or_else(|| request.uri().path(), |original| original.path());
    if !path.starts_with(ANTHROPIC_PATH) {
        return Err(refused.into_response());
    }
    let problem = refused.problem();
    let kind = if problem.status() == axum::http::StatusCode::UNAUTHORIZED {
        "authentication_error"
    } else {
        "permission_error"
    };
    let message = if kind == "authentication_error" {
        "Send a studio access key in the x-api-key header, or as Authorization: Bearer. Make one under AI, Access keys."
    } else {
        problem.message()
    };
    Err((
        problem.status(),
        Json(json!({ "type": "error", "error": { "type": kind, "message": message } })),
    )
        .into_response())
}

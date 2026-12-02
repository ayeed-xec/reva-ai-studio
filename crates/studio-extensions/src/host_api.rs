use axum::body::Bytes;
use axum::extract::{OriginalUri, Path, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde_json::{Map, Value, json};
use studio_db::audit::{AuditId, NewAuditEvent};
use studio_extension::token::KeySet;
use studio_plugin::Problem;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::domain::Installation;
use crate::error::{ExtensionError, problem};
use crate::keys::token_hash;
use crate::manifest::is_event_name;
use crate::permissions::PEOPLE_LIST_USERS;
use crate::{Extensions, store};

const VALUE_LIMIT: usize = 64 * 1024;

#[derive(Clone)]
pub struct Installed(Installation);

pub async fn authenticate(
    State(extensions): State<Extensions>,
    mut request: Request,
    next: Next,
) -> Response {
    let token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::to_owned);
    let installation = match extensions.installation_calling(token.as_deref()).await {
        Ok(Some(installation)) => installation,
        Ok(None) => {
            return problem(
                StatusCode::UNAUTHORIZED,
                "invalid_installation_token",
                "Send the access key the administrator was shown when approving this add-on. A removed or turned-off add-on's key no longer works.",
            );
        }
        Err(error) => return error.into_response(),
    };
    let now = extensions.0.clock.now();
    if let Err(wait) = extensions
        .0
        .limit
        .admit(installation.id, now.unix_timestamp())
    {
        return (
            [(header::RETRY_AFTER, wait.to_string())],
            Problem::new(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                format!(
                    "This add-on has made too many calls this minute. Try again in {wait} seconds."
                ),
            ),
        )
            .into_response();
    }
    let audit = AuditId::generate();
    let label = installation.audit_label();
    let path = request.extensions().get::<OriginalUri>().map_or_else(
        || request.uri().path().to_owned(),
        |uri| uri.path().to_owned(),
    );
    let began = studio_db::store::begin_audit(
        &extensions.0.pool,
        &NewAuditEvent {
            id: audit,
            request_id: request
                .headers()
                .get("x-request-id")
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default(),
            actor: None,
            method: request.method().as_str(),
            path: &path,
            plugin: Some(&label),
            at: now,
        },
    )
    .await;
    if let Err(error) = began {
        return ExtensionError::from(error).into_response();
    }
    request.extensions_mut().insert(Installed(installation));
    let response = next.run(request).await;
    if let Err(error) = studio_db::store::finish_audit(
        &extensions.0.pool,
        audit,
        response.status().as_u16(),
        extensions.0.clock.now(),
    )
    .await
    {
        tracing::error!(%error, extension = %label, "the outcome of a host API call could not be recorded");
    }
    response
}

pub async fn get_value(
    State(extensions): State<Extensions>,
    Extension(Installed(installation)): Extension<Installed>,
    Path(key): Path<String>,
) -> Result<Response, ExtensionError> {
    if !is_key(&key) {
        return Ok(invalid_key());
    }
    Ok(
        match store::value(&extensions.0.pool, installation.id, &key).await? {
            Some(stored) => Json(entry(&key, &stored.value, stored.updated_at)).into_response(),
            None => problem(
                StatusCode::NOT_FOUND,
                "key_not_found",
                format!("Nothing is stored under {key}."),
            ),
        },
    )
}

pub async fn put_value(
    State(extensions): State<Extensions>,
    Extension(Installed(installation)): Extension<Installed>,
    Path(key): Path<String>,
    body: Bytes,
) -> Result<Response, ExtensionError> {
    if !is_key(&key) {
        return Ok(invalid_key());
    }
    let Some(value) = serde_json::from_slice::<Map<String, Value>>(&body)
        .ok()
        .filter(|request| request.len() == 1)
        .and_then(|mut request| request.remove("value"))
    else {
        return Ok(problem(
            StatusCode::BAD_REQUEST,
            "invalid_body",
            "Send {\"value\": ...} and nothing else.",
        ));
    };
    if too_large(&value) {
        return Ok(problem(
            StatusCode::PAYLOAD_TOO_LARGE,
            "value_too_large",
            "Values are limited to 64 KiB.",
        ));
    }
    let now = extensions.0.clock.now();
    store::put_value(&extensions.0.pool, installation.id, &key, &value, now).await?;
    Ok(Json(entry(&key, &value, now)).into_response())
}

pub async fn delete_value(
    State(extensions): State<Extensions>,
    Extension(Installed(installation)): Extension<Installed>,
    Path(key): Path<String>,
) -> Result<Response, ExtensionError> {
    if !is_key(&key) {
        return Ok(invalid_key());
    }
    store::delete_value(&extensions.0.pool, installation.id, &key).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub async fn publish_event(
    State(extensions): State<Extensions>,
    Extension(Installed(installation)): Extension<Installed>,
    body: Bytes,
) -> Result<Response, ExtensionError> {
    let request: Map<String, Value> = serde_json::from_slice(&body).unwrap_or_default();
    let (Some(event_type), Some(data), 2) = (
        request.get("type").and_then(Value::as_str),
        request.get("data").and_then(Value::as_object),
        request.len(),
    ) else {
        return Ok(problem(
            StatusCode::BAD_REQUEST,
            "invalid_event",
            "Send {\"type\": \"<id>.<name>\", \"data\": {...}}.",
        ));
    };
    let own = format!("{}.", installation.manifest.id);
    if !is_event_name(event_type) || !event_type.starts_with(&own) {
        return Ok(problem(
            StatusCode::FORBIDDEN,
            "event_outside_namespace",
            format!("Event types must look like {own}<name>."),
        ));
    }
    if too_large(&Value::Object(data.clone())) {
        return Ok(problem(
            StatusCode::PAYLOAD_TOO_LARGE,
            "event_too_large",
            "Event data is limited to 64 KiB.",
        ));
    }
    let id = extensions.publish(event_type, data.clone()).await?;
    Ok((StatusCode::ACCEPTED, Json(json!({ "id": id }))).into_response())
}

pub async fn get_user(
    State(extensions): State<Extensions>,
    Extension(Installed(installation)): Extension<Installed>,
    Path(user_id): Path<String>,
) -> Result<Response, ExtensionError> {
    if !installation.approves(PEOPLE_LIST_USERS) {
        return Ok(problem(
            StatusCode::FORBIDDEN,
            "permission_not_approved",
            "This add-on was not approved for people.list_users, so it cannot look people up.",
        ));
    }
    let person = match Uuid::parse_str(&user_id) {
        Ok(id) => store::person(&extensions.0.pool, id).await?,
        Err(_) => None,
    };
    Ok(match person {
        Some(person) => Json(json!({
            "id": person.id,
            "display_name": person.display_name,
            "email": person.email.unwrap_or_default(),
            "persona": person.persona,
        }))
        .into_response(),
        None => problem(
            StatusCode::NOT_FOUND,
            "user_not_found",
            "No person has that id.",
        ),
    })
}

pub async fn get_health(Extension(Installed(installation)): Extension<Installed>) -> Json<Value> {
    Json(json!({ "status": "ok", "protocol": "v1", "installation_id": installation.id }))
}

pub async fn signing_keys(State(extensions): State<Extensions>) -> Json<KeySet> {
    Json(extensions.0.keys.key_set())
}

impl Extensions {
    async fn installation_calling(
        &self,
        token: Option<&str>,
    ) -> Result<Option<Installation>, ExtensionError> {
        match token {
            Some(token) => store::installation_with_token(&self.0.pool, &token_hash(token)).await,
            None => Ok(None),
        }
    }
}

fn entry(key: &str, value: &Value, updated_at: time::OffsetDateTime) -> Value {
    json!({
        "key": key,
        "value": value,
        "updated_at": updated_at.format(&Rfc3339).unwrap_or_default(),
    })
}

fn is_key(key: &str) -> bool {
    (1..=200).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
}

fn invalid_key() -> Response {
    problem(
        StatusCode::BAD_REQUEST,
        "invalid_key",
        "Keys are 1 to 200 letters, digits, dots, underscores, colons or hyphens.",
    )
}

fn too_large(value: &Value) -> bool {
    serde_json::to_vec(value).map_or(true, |bytes| bytes.len() > VALUE_LIMIT)
}

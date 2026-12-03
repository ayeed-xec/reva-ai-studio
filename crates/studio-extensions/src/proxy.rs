use std::time::Duration;

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{OriginalUri, Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use studio_auth::session::Principal;
use studio_db::audit::{AuditId, NewAuditEvent};
use studio_extension::token::{Claims, Persona};
use studio_plugin::{Caller, Problem};

use crate::domain::{Installation, InstallationState};
use crate::error::{ExtensionError, UNAVAILABLE_MESSAGE, problem};
use crate::{Extensions, permissions, store};

const FORWARD_TIMEOUT: Duration = Duration::from_secs(30);
const ANSWER_LIMIT: usize = 10 * 1024 * 1024;
const REQUEST_LIMIT: usize = 2 * 1024 * 1024;
const TOKEN_LIFETIME_SECONDS: i64 = 60;
const REQUEST_ID: &str = "x-request-id";
const PAGE_SANDBOX: &str =
    "sandbox allow-scripts allow-forms allow-popups allow-popups-to-escape-sandbox";

pub struct Proxied {
    extension_id: String,
    uri: Uri,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
}

pub async fn proxy(
    State(extensions): State<Extensions>,
    Path((extension_id, _)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let caller = parts.extensions.get::<Caller>().cloned();
    let principal = parts.extensions.get::<Principal>().cloned();
    let (Some(caller), Some(principal)) = (caller, principal) else {
        return Problem::sign_in_required().into_response();
    };
    let Ok(body) = to_bytes(body, REQUEST_LIMIT).await else {
        return problem(
            StatusCode::PAYLOAD_TOO_LARGE,
            "request_too_large",
            "What you sent is larger than add-ons accept. Send less at a time.",
        );
    };
    let uri = parts
        .extensions
        .get::<OriginalUri>()
        .map_or_else(|| parts.uri.clone(), |original| original.0.clone());
    let proxied = Proxied {
        extension_id,
        uri,
        method: parts.method,
        headers: parts.headers,
        body,
    };
    extensions
        .forward(&caller, &principal, proxied)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

impl Extensions {
    async fn forward(
        &self,
        caller: &Caller,
        principal: &Principal,
        proxied: Proxied,
    ) -> Result<Response, ExtensionError> {
        let prefix = format!("/api/ext/{}", proxied.extension_id);
        let Some(rest) = proxied
            .uri
            .path()
            .strip_prefix(&prefix)
            .filter(|rest| is_forwardable(rest))
        else {
            return Ok(no_such_page());
        };
        let Some(installation) = store::installation_for(&self.0.pool, &proxied.extension_id)
            .await?
            .filter(|installation| installation.state != InstallationState::WaitingForApproval)
        else {
            return Ok(no_such_page());
        };
        let Some(required) = installation
            .manifest
            .permission_for(proxied.method.as_str(), rest)
            .map(str::to_owned)
        else {
            return Ok(no_such_page());
        };
        let held =
            permissions::permission(&required).is_some_and(|permission| caller.holds(permission));
        if !held || !installation.approves(&required) {
            return Ok(problem(
                StatusCode::FORBIDDEN,
                "forbidden",
                format!(
                    "Your account does not have the {required} permission this add-on page needs. Ask the platform administrator if you need it."
                ),
            ));
        }
        let audit = AuditId::generate();
        let label = installation.audit_label();
        studio_db::store::begin_audit(
            &self.0.pool,
            &NewAuditEvent {
                id: audit,
                request_id: proxied
                    .headers
                    .get(REQUEST_ID)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default(),
                actor: Some(caller.user().as_uuid()),
                method: proxied.method.as_str(),
                path: proxied.uri.path(),
                plugin: Some(&label),
                at: self.0.clock.now(),
            },
        )
        .await?;
        let response = self
            .send(&installation, caller, principal, audit, rest, &proxied)
            .await
            .unwrap_or_else(IntoResponse::into_response);
        if let Err(error) = studio_db::store::finish_audit(
            &self.0.pool,
            audit,
            response.status().as_u16(),
            self.0.clock.now(),
        )
        .await
        {
            tracing::error!(%error, extension = %label, "the outcome of a proxied call could not be recorded");
        }
        Ok(response)
    }

    async fn send(
        &self,
        installation: &Installation,
        caller: &Caller,
        principal: &Principal,
        audit: AuditId,
        rest: &str,
        proxied: &Proxied,
    ) -> Result<Response, ExtensionError> {
        if installation.state == InstallationState::Off {
            return Ok(problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "extension_turned_off",
                "An administrator has turned this add-on off. Ask them if you need it.",
            ));
        }
        if !installation.is_available() {
            return Ok(unavailable());
        }
        let token = self
            .0
            .keys
            .sign(&self.claims(installation, caller, principal, audit))?;
        let query = proxied
            .uri
            .query()
            .map(|query| format!("?{query}"))
            .unwrap_or_default();
        let mut request = self
            .0
            .http
            .request(
                proxied.method.clone(),
                format!("{}{rest}{query}", installation.manifest.base_url),
            )
            .bearer_auth(token)
            .timeout(FORWARD_TIMEOUT)
            .body(proxied.body.clone());
        if let Some(content_type) = proxied.headers.get(header::CONTENT_TYPE) {
            request = request.header(header::CONTENT_TYPE, content_type);
        }
        let Ok(mut answer) = request.send().await else {
            store::record_failed_call(&self.0.pool, installation.id).await?;
            return Ok(unavailable());
        };
        let mut body = Vec::new();
        loop {
            match answer.chunk().await {
                Ok(Some(chunk)) if body.len().saturating_add(chunk.len()) <= ANSWER_LIMIT => {
                    body.extend_from_slice(&chunk);
                }
                Ok(None) => break,
                Ok(Some(_)) | Err(_) => {
                    store::record_failed_call(&self.0.pool, installation.id).await?;
                    return Ok(unavailable());
                }
            }
        }
        let mut response = Response::new(Body::from(body));
        *response.status_mut() = answer.status();
        let headers = response.headers_mut();
        if let Some(content_type) = answer.headers().get(header::CONTENT_TYPE) {
            headers.insert(header::CONTENT_TYPE, content_type.clone());
        }
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(PAGE_SANDBOX),
        );
        headers.insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
        Ok(response)
    }

    fn claims(
        &self,
        installation: &Installation,
        caller: &Caller,
        principal: &Principal,
        audit: AuditId,
    ) -> Claims {
        let now = self.0.clock.now().unix_timestamp();
        Claims {
            iss: self.0.issuer.clone(),
            aud: installation.manifest.id.clone(),
            sub: caller.user().as_uuid().to_string(),
            installation_id: installation.id.to_string(),
            persona: persona(&principal.roles),
            permissions: installation
                .approved
                .iter()
                .filter(|name| {
                    permissions::permission(name).is_some_and(|permission| caller.holds(permission))
                })
                .cloned()
                .collect(),
            jti: audit.as_uuid().to_string(),
            iat: now,
            exp: now.saturating_add(TOKEN_LIFETIME_SECONDS),
        }
    }
}

fn persona(roles: &[String]) -> Persona {
    let held = |key: &str| roles.iter().any(|role| role.eq_ignore_ascii_case(key));
    if held("admin") {
        Persona::Admin
    } else if held("faculty") {
        Persona::Faculty
    } else if held("researcher") {
        Persona::Researcher
    } else {
        Persona::Student
    }
}

fn unavailable() -> Response {
    problem(
        StatusCode::SERVICE_UNAVAILABLE,
        "extension_unavailable",
        UNAVAILABLE_MESSAGE,
    )
}

fn no_such_page() -> Response {
    problem(
        StatusCode::NOT_FOUND,
        "not_found",
        "There is no add-on page at this address. Check the link, or go back to the add-ons list.",
    )
}

fn is_forwardable(rest: &str) -> bool {
    rest.strip_prefix('/').is_some_and(|path| {
        path.split('/').all(|segment| {
            let lowered = segment.to_ascii_lowercase();
            let dots = lowered.replace("%2e", ".");
            !segment.is_empty()
                && dots != "."
                && dots != ".."
                && !lowered.contains("%2f")
                && !lowered.contains("%5c")
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._~-%".contains(&byte))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::is_forwardable;

    #[test]
    fn forwards_only_plain_paths_without_dot_segments() {
        assert!(is_forwardable("/greeting"));
        assert!(is_forwardable("/items/42/notes"));
        assert!(!is_forwardable("/items/../admin"));
        assert!(!is_forwardable("/items/%2E%2e/admin"));
        assert!(!is_forwardable("/items//notes"));
        assert!(!is_forwardable("/items/a%2F..%2Fadmin"));
        assert!(!is_forwardable("/items/a%5c..%5Cadmin"));
        assert!(!is_forwardable("/@evil.example/"));
        assert!(!is_forwardable("greeting"));
    }
}

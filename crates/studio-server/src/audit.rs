use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;
use studio_auth::oidc::CALLBACK_PATH;
use studio_auth::session::SignedIn;
use studio_db::audit::{AuditId, NewAuditEvent};
use studio_db::store;
use studio_extensions::Extensions;
use studio_plugin::Caller;

use crate::HostState;
use crate::error::ServerError;
use crate::router::REQUEST_ID;

pub(crate) async fn record(
    State(host): State<HostState>,
    request: Request,
    next: Next,
) -> Result<Response, ServerError> {
    let signs_in = request.uri().path() == CALLBACK_PATH;
    if (is_read(request.method()) && !signs_in) || Extensions::audits_itself(request.uri().path()) {
        return Ok(next.run(request).await);
    }

    let id = AuditId::generate();
    let path = request.uri().path().to_owned();
    let event_actor = request
        .extensions()
        .get::<Caller>()
        .map(|caller| caller.user().as_uuid());
    let event = NewAuditEvent {
        id,
        request_id: request
            .headers()
            .get(REQUEST_ID)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default(),
        actor: event_actor,
        method: request.method().as_str(),
        path: &path,
        plugin: host.plugin_for(&path),
        at: host.plugin.clock.now(),
    };
    store::begin_audit(host.plugin.db.pool(), &event)
        .await
        .map_err(ServerError::AuditUnavailable)?;

    let response = next.run(request).await;
    if event_actor.is_none()
        && let Some(SignedIn(user)) = response.extensions().get::<SignedIn>().copied()
        && let Err(error) = store::name_audit_actor(host.plugin.db.pool(), id, user.as_uuid()).await
    {
        tracing::error!(%error, %path, "the person who signed in could not be added to the audit log");
    }

    let finished = store::finish_audit(
        host.plugin.db.pool(),
        id,
        response.status().as_u16(),
        host.plugin.clock.now(),
    )
    .await;
    if let Err(error) = finished {
        tracing::error!(%error, %path, "the outcome of an audited write could not be recorded");
    }
    Ok(response)
}

pub(crate) fn is_read(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

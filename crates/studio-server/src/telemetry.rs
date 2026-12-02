use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;
use studio_observability::Metrics;

use crate::HostState;
use crate::error::ServerError;

const HOST_LABEL: &str = "host";

pub(crate) async fn observe(
    State(host): State<HostState>,
    request: Request,
    next: Next,
) -> Response {
    let plugin = host.plugin_for(request.uri().path()).unwrap_or(HOST_LABEL);
    let method = method_label(request.method());
    let started = Instant::now();

    let response = next.run(request).await;

    host.metrics.observe_request(
        plugin,
        method,
        response.status().as_u16(),
        started.elapsed(),
    );
    response
}

pub(crate) async fn render(State(metrics): State<Arc<Metrics>>) -> Result<String, ServerError> {
    metrics.render().map_err(ServerError::MetricsUnavailable)
}

fn method_label(method: &Method) -> &'static str {
    match *method {
        Method::GET => "GET",
        Method::HEAD => "HEAD",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::PATCH => "PATCH",
        Method::DELETE => "DELETE",
        Method::OPTIONS => "OPTIONS",
        _ => "OTHER",
    }
}

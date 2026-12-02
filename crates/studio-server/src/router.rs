use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::extract::Request;
use axum::middleware::{from_fn, from_fn_with_state};
use axum::routing::{any, get};
use studio_auth::http::AuthState;
use studio_observability::Metrics;
use studio_plugin::Routes;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use tracing::{Level, Span};

use crate::error::ServerError;
use crate::registry::Registry;
use crate::session::Sessions;
use crate::shell::{self, Navigation};
use crate::{HostState, access, audit, browser, health, session, telemetry};

pub(crate) const REQUEST_ID: &str = "x-request-id";

pub fn build(
    registry: &Registry,
    host: HostState,
    auth: AuthState,
    web_dir: Option<&Path>,
) -> Router {
    let shell = mount(shell::routes()).with_state(Navigation::new(registry.navigation()));
    let api = registry
        .routes()
        .fold(
            Router::new().nest(&format!("/{}", shell::ID), shell),
            |api, (id, routes)| {
                api.nest(
                    &format!("/{id}"),
                    mount(routes).with_state(host.plugin.clone()),
                )
            },
        )
        .fallback(not_found);
    let sign_in = studio_auth::http::routes(auth.clone())
        .into_iter()
        .fold(Router::new(), |router, (path, handler)| {
            router.route(path, handler)
        });
    let app = Router::new()
        .route("/healthz", get(health::live))
        .route("/readyz", get(health::ready))
        .route("/.well-known/{*path}", any(not_found))
        .nest("/api", api)
        .with_state(host.clone())
        .merge(sign_in);
    let app = match web_dir {
        Some(root) => app.fallback_service(
            ServeDir::new(root).fallback(ServeFile::new(root.join("index.html"))),
        ),
        None => app.fallback(not_found),
    };

    app.layer(from_fn_with_state(host.clone(), audit::record))
        .layer(from_fn(browser::refuse_cross_site_writes))
        .layer(from_fn(browser::protect_pages))
        .layer(from_fn_with_state(
            Sessions::new(auth, registry.catalogue()),
            session::identify,
        ))
        .layer(from_fn_with_state(host, telemetry::observe))
        .layer(PropagateRequestIdLayer::x_request_id())
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(request_span)
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        )
        .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))
}

pub fn metrics(metrics: Arc<Metrics>) -> Router {
    Router::new()
        .route("/metrics", get(telemetry::render))
        .with_state(metrics)
}

fn mount<S>(routes: Routes<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    routes.into_iter().fold(Router::new(), |router, route| {
        let path = route.path();
        let permission = route.permission();
        let guarded = route
            .into_handler()
            .route_layer(from_fn(move |request, next| {
                access::authorize(permission, request, next)
            }));
        router.route(path, guarded)
    })
}

async fn not_found() -> ServerError {
    ServerError::NotFound
}

fn request_span(request: &Request) -> Span {
    let request_id = request
        .headers()
        .get(REQUEST_ID)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    tracing::info_span!(
        "request",
        method = %request.method(),
        path = %request.uri().path(),
        request_id,
    )
}

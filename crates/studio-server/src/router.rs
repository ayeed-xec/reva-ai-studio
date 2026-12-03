use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::extract::Request;
use axum::middleware::{from_fn, from_fn_with_state};
use axum::routing::{any, get, post};
use studio_auth::http::AuthState;
use studio_extensions::Extensions;
use studio_observability::Metrics;
use studio_plugin::{Features, Plugin, Routes};
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use tracing::{Level, Span};

use crate::error::ServerError;
use crate::registry::Registry;
use crate::session::Sessions;
use crate::settings::{self, FeatureList, features};
use crate::shell::{self, Navigation};
use crate::{HostState, access, audit, browser, health, session, telemetry};

pub(crate) const REQUEST_ID: &str = "x-request-id";

pub fn build(
    registry: &Registry,
    host: HostState,
    auth: AuthState,
    web_dir: Option<&Path>,
) -> Router {
    let features = host.plugin.features.clone();
    let list = feature_list(registry, host.extensions.as_ref());
    let mut navigation = registry.navigation();
    if host.extensions.is_some() {
        navigation.extend(studio_extensions::NAV.map(|entry| (studio_extensions::ID, entry)));
    }
    if host.settings.is_some() {
        navigation.extend(settings::NAV.map(|entry| (settings::ID, entry)));
    }
    navigation.push((settings::ID, features::NAV));
    let shell = mount(shell::routes()).with_state(Navigation::new(navigation, features.clone()));
    let api = registry.routes().fold(
        Router::new().nest(&format!("/{}", shell::ID), shell),
        |api, (id, routes)| {
            api.nest(
                &format!("/{id}"),
                switchable(mount(routes).with_state(host.plugin.clone()), &features, id),
            )
        },
    );
    let feature_routes = mount(features::routes())
        .with_state(features::Desk::new(list.clone(), host.plugin.clone()));
    let api = match host.settings.clone() {
        Some(settings) => api.nest(
            &format!("/{}", settings::ID),
            mount(settings::routes())
                .with_state(settings)
                .merge(feature_routes),
        ),
        None => api.nest(&format!("/{}", settings::ID), feature_routes),
    };
    let api = match host.extensions.clone() {
        Some(extensions) => api
            .nest(
                "/extensions",
                switchable(
                    extension_routes(extensions.clone()),
                    &features,
                    studio_extensions::ID,
                ),
            )
            .route(
                "/ext/{extension}/{*rest}",
                any(studio_extensions::proxy)
                    .with_state(extensions)
                    .layer(from_fn_with_state(
                        features::Switch::new(features.clone(), studio_extensions::ID),
                        features::guard,
                    )),
            ),
        None => api,
    }
    .fallback(not_found);
    let keys = host.extensions.clone().map_or_else(
        || any(not_found),
        |extensions| get(studio_extensions::signing_keys).with_state(extensions),
    );
    let sign_in = studio_auth::http::routes(auth.clone())
        .into_iter()
        .fold(Router::new(), |router, (path, handler)| {
            router.route(path, handler)
        });
    let app = Router::new()
        .route("/healthz", get(health::live))
        .route("/readyz", get(health::ready))
        .route("/.well-known/jwks.json", keys)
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
            Sessions::new(auth, registry.catalogue(), host.plugin.clone(), list),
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

pub fn feature_list(registry: &Registry, extensions: Option<&Extensions>) -> FeatureList {
    FeatureList::new(
        registry,
        extensions.map(|extensions| Arc::new(extensions.addons()) as Arc<dyn Plugin>),
    )
}

fn switchable<S>(router: Router<S>, features: &Features, id: &'static str) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    router.layer(from_fn_with_state(
        features::Switch::new(features.clone(), id),
        features::guard,
    ))
}

fn extension_routes(extensions: Extensions) -> Router<HostState> {
    let host_api = Router::new()
        .route(
            "/v1/kv/{key}",
            get(studio_extensions::get_value)
                .put(studio_extensions::put_value)
                .delete(studio_extensions::delete_value),
        )
        .route("/v1/events", post(studio_extensions::publish_event))
        .route("/v1/users/{user_id}", get(studio_extensions::get_user))
        .route("/v1/health", get(studio_extensions::get_health))
        .route_layer(from_fn_with_state(
            extensions.clone(),
            studio_extensions::authenticate,
        ));
    mount(studio_extensions::admin_routes())
        .merge(host_api)
        .with_state(extensions)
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

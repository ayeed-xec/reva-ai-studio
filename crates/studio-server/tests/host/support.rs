use std::error::Error;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use serde_json::Value;
use sqlx::PgPool;
use studio_db::TestDb;
use studio_observability::Metrics;
use studio_plugin::{
    Caller, Clock, EventBus, ManualClock, Permission, Plugin, PluginState, UserId,
};
use studio_server::registry::Registry;
use studio_server::{HostState, router};
use time::OffsetDateTime;
use tower::ServiceExt;
use uuid::Uuid;

pub type TestResult = Result<(), Box<dyn Error>>;

const MONDAY_NINE_AM: i64 = 1_796_115_600;

pub struct Host {
    pub app: Router,
    pub state: PluginState,
    pub clock: Arc<ManualClock>,
    pub metrics: Arc<Metrics>,
    pub registry: Registry,
    database: TestDb,
}

pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub text: String,
}

pub async fn host(plugins: Vec<Box<dyn Plugin>>) -> Result<Host, Box<dyn Error>> {
    let database = TestDb::new().await?;
    let registry = Registry::new(plugins)?;
    let clock = Arc::new(ManualClock::starting_at(
        OffsetDateTime::from_unix_timestamp(MONDAY_NINE_AM)?,
    ));
    let shared_clock: Arc<dyn Clock> = clock.clone();
    let state = PluginState::new(
        database.db().clone(),
        EventBus::new(registry.subscriptions()),
        shared_clock,
    );
    let metrics = Arc::new(Metrics::new()?);
    let app = router::build(
        &registry,
        HostState::new(state.clone(), Arc::clone(&metrics), &registry),
    );
    Ok(Host {
        app,
        state,
        clock,
        metrics,
        registry,
        database,
    })
}

pub fn caller(permissions: &[Permission]) -> Caller {
    Caller::new(
        UserId::from_uuid(Uuid::now_v7()),
        permissions.iter().copied(),
    )
}

pub fn request(
    method: Method,
    uri: &str,
    caller: Option<Caller>,
    body: Option<&Value>,
) -> Result<Request<Body>, Box<dyn Error>> {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(caller) = caller {
        builder = builder.extension(caller);
    }
    let request = match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(body)?))?,
        None => builder.body(Body::empty())?,
    };
    Ok(request)
}

pub async fn answer(app: &Router, request: Request<Body>) -> Result<Answer, Box<dyn Error>> {
    let response = app.clone().oneshot(request).await?;
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), usize::MAX).await?;
    Ok(Answer {
        status,
        headers,
        text: String::from_utf8(bytes.to_vec())?,
    })
}

impl Host {
    pub async fn send(
        &self,
        method: Method,
        uri: &str,
        caller: Option<Caller>,
        body: Option<&Value>,
    ) -> Result<Answer, Box<dyn Error>> {
        answer(&self.app, request(method, uri, caller, body)?).await
    }

    pub fn pool(&self) -> &PgPool {
        self.database.db().pool()
    }
}

impl Answer {
    pub fn json(&self) -> Result<Value, Box<dyn Error>> {
        Ok(serde_json::from_str(&self.text)?)
    }

    pub fn request_id(&self) -> Result<&str, Box<dyn Error>> {
        Ok(self
            .headers
            .get("x-request-id")
            .ok_or("the response has no x-request-id header")?
            .to_str()?)
    }
}

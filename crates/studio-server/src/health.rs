use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Serialize;
use studio_db::store;

use crate::HostState;

const DATABASE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Serialize)]
pub(crate) struct Liveness {
    status: &'static str,
}

#[derive(Serialize)]
pub(crate) struct Readiness {
    status: &'static str,
    checks: Vec<Check>,
}

#[derive(Serialize)]
struct Check {
    name: &'static str,
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<&'static str>,
}

impl Check {
    fn passing(name: &'static str) -> Self {
        Self {
            name,
            status: "ok",
            detail: None,
        }
    }

    fn failing(name: &'static str, detail: &'static str) -> Self {
        Self {
            name,
            status: "failing",
            detail: Some(detail),
        }
    }

    fn passed(&self) -> bool {
        self.detail.is_none()
    }
}

pub(crate) async fn live() -> Json<Liveness> {
    Json(Liveness { status: "ok" })
}

pub(crate) async fn ready(State(host): State<HostState>) -> (StatusCode, Json<Readiness>) {
    let checks = vec![database(&host).await];
    if checks.iter().all(Check::passed) {
        let body = Readiness {
            status: "ready",
            checks,
        };
        (StatusCode::OK, Json(body))
    } else {
        let body = Readiness {
            status: "not_ready",
            checks,
        };
        (StatusCode::SERVICE_UNAVAILABLE, Json(body))
    }
}

async fn database(host: &HostState) -> Check {
    match tokio::time::timeout(DATABASE_TIMEOUT, store::ping(host.plugin.db.pool())).await {
        Ok(Ok(())) => Check::passing("database"),
        Ok(Err(error)) => {
            tracing::warn!(%error, "readiness check: database query failed");
            Check::failing("database", "the database refused the readiness query")
        }
        Err(_) => Check::failing("database", "the database did not answer within 2 seconds"),
    }
}

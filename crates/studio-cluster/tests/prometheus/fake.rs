use std::collections::HashMap;
use std::error::Error;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde_json::Value;
use studio_auth::secret::SecretString;
use studio_cluster::prometheus::PrometheusSource;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::net::TcpListener;
use url::Url;

pub type TestResult<T = ()> = Result<T, Box<dyn Error>>;

pub const SERVICE_TOKEN: &str = "fixture-service-token";
pub const MEBIBYTE: f64 = 1_048_576.0;

const FIXTURE_START: i64 = 1_796_202_000;

const PROXY_PATH: &str = "/k8s/clusters/local/api/v1/namespaces/cattle-monitoring-system/services/http:rancher-monitoring-prometheus:9090/proxy";
const NOT_AUTHENTICATED: &str = r#"{"type":"error","status":"401","message":"must authenticate"}"#;
const EMPTY_VECTOR: &str = r#"{"status":"success","data":{"resultType":"vector","result":[]}}"#;
const EMPTY_MATRIX: &str = r#"{"status":"success","data":{"resultType":"matrix","result":[]}}"#;
const MISSING_RANGE: &str =
    r#"{"status":"error","errorType":"bad_data","error":"start, end and step are required"}"#;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Endpoint {
    Instant,
    Range,
}

pub struct Fixture {
    endpoint: Option<Endpoint>,
    needle: &'static str,
    status: StatusCode,
    body: &'static str,
}

impl Fixture {
    pub fn instant(needle: &'static str, body: &'static str) -> Self {
        Self {
            endpoint: Some(Endpoint::Instant),
            needle,
            status: StatusCode::OK,
            body,
        }
    }

    pub fn range(needle: &'static str, body: &'static str) -> Self {
        Self {
            endpoint: Some(Endpoint::Range),
            needle,
            status: StatusCode::OK,
            body,
        }
    }

    pub fn every_query(status: StatusCode, body: &'static str) -> Self {
        Self {
            endpoint: None,
            needle: "",
            status,
            body,
        }
    }
}

pub struct FakePrometheus {
    pub endpoint: Url,
}

impl FakePrometheus {
    pub async fn start(fixtures: Vec<Fixture>) -> TestResult<Self> {
        let listener = TcpListener::bind("localhost:0").await?;
        let port = listener.local_addr()?.port();
        let endpoint = Url::parse(&format!("http://localhost:{port}{PROXY_PATH}"))?;
        let app = Router::new()
            .route(&format!("{PROXY_PATH}/api/v1/query"), get(instant))
            .route(&format!("{PROXY_PATH}/api/v1/query_range"), get(range))
            .with_state(Arc::new(fixtures));
        tokio::spawn(async move { axum::serve(listener, app).await });
        Ok(Self { endpoint })
    }

    pub fn source(&self) -> TestResult<PrometheusSource> {
        self.source_with_token(SERVICE_TOKEN)
    }

    pub fn source_with_token(&self, token: &str) -> TestResult<PrometheusSource> {
        Ok(PrometheusSource::new(
            http_client()?,
            &self.endpoint,
            SecretString::new(token),
        )?)
    }
}

pub fn http_client() -> TestResult<reqwest::Client> {
    Ok(reqwest::Client::builder().no_proxy().build()?)
}

async fn instant(
    State(fixtures): State<Arc<Vec<Fixture>>>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    answer(&fixtures, Endpoint::Instant, &headers, &params)
}

async fn range(
    State(fixtures): State<Arc<Vec<Fixture>>>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    answer(&fixtures, Endpoint::Range, &headers, &params)
}

fn answer(
    fixtures: &[Fixture],
    endpoint: Endpoint,
    headers: &HeaderMap,
    params: &HashMap<String, String>,
) -> Response {
    let bearer = format!("Bearer {SERVICE_TOKEN}");
    if headers
        .get(header::AUTHORIZATION)
        .map(HeaderValue::as_bytes)
        != Some(bearer.as_bytes())
    {
        return (StatusCode::UNAUTHORIZED, NOT_AUTHENTICATED).into_response();
    }
    let query = params.get("query").map_or("", String::as_str);
    let fixture = fixtures.iter().find(|fixture| {
        fixture.endpoint.is_none_or(|served| served == endpoint) && query.contains(fixture.needle)
    });
    match (fixture, endpoint) {
        (Some(fixture), Endpoint::Range) if fixture.status.is_success() => {
            inside_window(fixture.body, params)
        }
        (Some(fixture), _) => (fixture.status, fixture.body).into_response(),
        (None, Endpoint::Instant) => EMPTY_VECTOR.into_response(),
        (None, Endpoint::Range) => EMPTY_MATRIX.into_response(),
    }
}

fn inside_window(body: &str, params: &HashMap<String, String>) -> Response {
    let (Some(start), Some(end), true) = (
        unix_seconds(params.get("start")),
        unix_seconds(params.get("end")),
        params.contains_key("step"),
    ) else {
        return (StatusCode::BAD_REQUEST, MISSING_RANGE).into_response();
    };
    let Ok(mut matrix) = serde_json::from_str::<Value>(body) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    for series in matrix["data"]["result"]
        .as_array_mut()
        .into_iter()
        .flatten()
    {
        if let Some(values) = series["values"].as_array_mut() {
            values.retain(|sample| {
                sample[0]
                    .as_i64()
                    .is_some_and(|at| start <= at && at <= end)
            });
        }
    }
    matrix.to_string().into_response()
}

fn unix_seconds(value: Option<&String>) -> Option<i64> {
    OffsetDateTime::parse(value?, &Rfc3339)
        .ok()
        .map(OffsetDateTime::unix_timestamp)
}

pub fn fixture_time(seconds_after_start: i64) -> TestResult<OffsetDateTime> {
    Ok(OffsetDateTime::from_unix_timestamp(
        FIXTURE_START + seconds_after_start,
    )?)
}

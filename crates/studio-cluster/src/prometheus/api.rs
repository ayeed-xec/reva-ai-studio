use std::collections::HashMap;
use std::time::Duration;

use reqwest::StatusCode;
use serde::Deserialize;
use studio_auth::secret::SecretString;
use studio_ports::metrics::{MetricsError, Point, RangeQuery};
use thiserror::Error;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use url::{Host, Url};

const QUERY_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) type Labels = HashMap<String, String>;

pub(super) struct Sample {
    pub(super) labels: Labels,
    pub(super) value: f64,
}

pub(super) struct Series {
    pub(super) labels: Labels,
    pub(super) points: Vec<Point>,
}

#[derive(Debug, Error)]
#[error(
    "the Prometheus endpoint `{0}` must be an https URL ending at the Prometheus root, such as its service proxy path; plain http is accepted only on this machine, because the cluster token travels with every query"
)]
pub struct InvalidEndpoint(Url);

pub(super) struct PrometheusApi {
    http: reqwest::Client,
    token: SecretString,
    instant_url: Url,
    range_url: Url,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
enum Answer {
    Success {
        data: Outcome,
    },
    Error {
        #[serde(rename = "errorType")]
        error_type: String,
        error: String,
    },
}

#[derive(Deserialize)]
#[serde(tag = "resultType", content = "result", rename_all = "lowercase")]
enum Outcome {
    Vector(Vec<RawSample>),
    Matrix(Vec<RawSeries>),
}

#[derive(Deserialize)]
struct RawSample {
    metric: Labels,
    value: (f64, String),
}

#[derive(Deserialize)]
struct RawSeries {
    metric: Labels,
    values: Vec<(f64, String)>,
}

impl PrometheusApi {
    pub(super) fn new(
        http: reqwest::Client,
        endpoint: &Url,
        token: SecretString,
    ) -> Result<Self, InvalidEndpoint> {
        let local = endpoint.scheme() == "http"
            && match endpoint.host() {
                Some(Host::Domain(name)) => name == "localhost",
                Some(Host::Ipv4(address)) => address.is_loopback(),
                Some(Host::Ipv6(address)) => address.is_loopback(),
                None => false,
            };
        if !(endpoint.scheme() == "https" || local) {
            return Err(InvalidEndpoint(endpoint.clone()));
        }
        Ok(Self {
            http,
            token,
            instant_url: api_url(endpoint, "query")?,
            range_url: api_url(endpoint, "query_range")?,
        })
    }

    pub(super) async fn instant(&self, query: &str) -> Result<Vec<Sample>, MetricsError> {
        let params = [("query", query.to_owned())];
        match self.fetch(&self.instant_url, &params).await? {
            Outcome::Vector(samples) => Ok(samples.into_iter().filter_map(measured).collect()),
            Outcome::Matrix(_) => Err(unexpected("a range result to an instant query")),
        }
    }

    pub(super) async fn range(
        &self,
        query: &str,
        window: &RangeQuery,
    ) -> Result<Vec<Series>, MetricsError> {
        let params = [
            ("query", query.to_owned()),
            ("start", timestamp(window.start())?),
            ("end", timestamp(window.end())?),
            ("step", window.step().as_secs_f64().to_string()),
        ];
        match self.fetch(&self.range_url, &params).await? {
            Outcome::Matrix(series) => Ok(series
                .into_iter()
                .map(|series| Series {
                    labels: series.metric,
                    points: series
                        .values
                        .into_iter()
                        .filter_map(point)
                        .filter(|point| window.contains(point.at))
                        .collect(),
                })
                .collect()),
            Outcome::Vector(_) => Err(unexpected("an instant result to a range query")),
        }
    }

    async fn fetch(&self, url: &Url, params: &[(&str, String)]) -> Result<Outcome, MetricsError> {
        let response = self
            .http
            .get(url.clone())
            .bearer_auth(self.token.expose())
            .query(params)
            .timeout(QUERY_TIMEOUT)
            .send()
            .await
            .map_err(|error| not_reached(&error))?;
        let status = response.status();
        let body = response
            .bytes()
            .await
            .map_err(|error| not_reached(&error))?;
        match serde_json::from_slice::<Answer>(&body) {
            Ok(Answer::Success { data }) => Ok(data),
            Ok(Answer::Error { error_type, error }) => {
                Err(refused(status, format!("{error_type}: {error}")))
            }
            Err(_) if status.is_success() => {
                Err(unexpected("an answer that is not a query result"))
            }
            Err(_) => Err(refused(status, format!("it answered {status}"))),
        }
    }
}

fn api_url(endpoint: &Url, operation: &str) -> Result<Url, InvalidEndpoint> {
    let mut url = endpoint.clone();
    url.path_segments_mut()
        .map_err(|()| InvalidEndpoint(endpoint.clone()))?
        .pop_if_empty()
        .extend(["api", "v1", operation]);
    Ok(url)
}

fn measured(sample: RawSample) -> Option<Sample> {
    let (_, value) = sample.value;
    Some(Sample {
        labels: sample.metric,
        value: finite(&value)?,
    })
}

fn point((at, value): (f64, String)) -> Option<Point> {
    Some(Point {
        at: instant_at(at)?,
        value: finite(&value)?,
    })
}

fn finite(value: &str) -> Option<f64> {
    value.parse::<f64>().ok().filter(|value| value.is_finite())
}

fn instant_at(unix_seconds: f64) -> Option<OffsetDateTime> {
    let milliseconds = Duration::try_from_secs_f64((unix_seconds * 1e3).round())
        .ok()?
        .as_secs();
    OffsetDateTime::UNIX_EPOCH.checked_add(time::Duration::milliseconds(
        i64::try_from(milliseconds).ok()?,
    ))
}

fn timestamp(at: OffsetDateTime) -> Result<String, MetricsError> {
    at.format(&Rfc3339)
        .map_err(|error| MetricsError::Rejected(format!("the time {at} cannot be sent: {error}")))
}

fn not_reached(error: &reqwest::Error) -> MetricsError {
    if error.is_timeout() {
        MetricsError::Unavailable(format!(
            "Prometheus did not answer within {} seconds",
            QUERY_TIMEOUT.as_secs()
        ))
    } else {
        MetricsError::Unavailable(error.to_string())
    }
}

fn refused(status: StatusCode, detail: String) -> MetricsError {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => MetricsError::Rejected(format!(
            "the cluster refused the service token with {status}; check the token file and that the token may read the Prometheus service proxy"
        )),
        status if status.is_server_error() => MetricsError::Unavailable(detail),
        _ => MetricsError::Rejected(detail),
    }
}

fn unexpected(what: &str) -> MetricsError {
    MetricsError::Unavailable(format!("Prometheus sent {what}"))
}

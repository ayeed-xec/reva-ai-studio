use std::time::Duration;

use reqwest::{RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;
use url::Url;

const CALL_TIMEOUT: Duration = Duration::from_secs(10);

include!(concat!(env!("OUT_DIR"), "/host_api.rs"));

#[derive(Debug, thiserror::Error)]
pub enum HostError {
    #[error("STUDIO_HOST_URL `{0}` is not an http or https URL the host API can be reached at")]
    InvalidHostUrl(String),
    #[error("the host could not be reached: {0}")]
    Unreachable(#[source] reqwest::Error),
    #[error("the host answered {status} {code}: {message}")]
    Problem {
        status: StatusCode,
        code: String,
        message: String,
    },
    #[error("the host answered {status} with a body this SDK cannot read: {source}")]
    UnreadableAnswer {
        status: StatusCode,
        #[source]
        source: reqwest::Error,
    },
}

impl HostError {
    pub fn status(&self) -> Option<StatusCode> {
        match self {
            Self::Problem { status, .. } | Self::UnreadableAnswer { status, .. } => Some(*status),
            Self::InvalidHostUrl(_) | Self::Unreachable(_) => None,
        }
    }
}

#[derive(Clone)]
pub struct HostClient {
    host_url: String,
    base: Url,
    installation_token: String,
    http: reqwest::Client,
}

impl HostClient {
    pub fn new(host_url: &str, installation_token: impl Into<String>) -> Result<Self, HostError> {
        let host_url = host_url.trim_end_matches('/').to_owned();
        let base = Url::parse(&host_url)
            .ok()
            .filter(|url| matches!(url.scheme(), "http" | "https") && !url.cannot_be_a_base())
            .ok_or_else(|| HostError::InvalidHostUrl(host_url.clone()))?;
        let http = reqwest::Client::builder()
            .timeout(CALL_TIMEOUT)
            .build()
            .map_err(HostError::Unreachable)?;
        Ok(Self {
            host_url,
            base,
            installation_token: installation_token.into(),
            http,
        })
    }

    pub fn host_url(&self) -> &str {
        &self.host_url
    }

    fn endpoint(&self, segments: &[&str]) -> Result<Url, HostError> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|()| HostError::InvalidHostUrl(self.host_url.clone()))?
            .pop_if_empty()
            .extend(segments);
        Ok(url)
    }
}

async fn send(request: RequestBuilder) -> Result<Response, HostError> {
    let response = request.send().await.map_err(HostError::Unreachable)?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let problem: Problem = response
        .json()
        .await
        .map_err(|source| HostError::UnreadableAnswer { status, source })?;
    Err(HostError::Problem {
        status,
        code: problem.code,
        message: problem.message,
    })
}

async fn read_json<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, HostError> {
    let response = send(request).await?;
    let status = response.status();
    response
        .json()
        .await
        .map_err(|source| HostError::UnreadableAnswer { status, source })
}

async fn read_empty(request: RequestBuilder) -> Result<(), HostError> {
    send(request).await.map(drop)
}

mod model;

use std::error::Error as _;
use std::num::NonZeroU32;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::{AUTHORIZATION, HeaderValue};
use reqwest::{Method, RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;
use studio_auth::secret::SecretString;
use studio_ports::notebooks::{
    HubToken, HubTokenId, HubUserName, NotebookError, NotebookRuntime, ServerSpec, ServerState,
};
use studio_ports::value::SecretText;
use thiserror::Error;
use time::OffsetDateTime;
use tokio::time::{Instant, sleep};
use url::Url;

use model::{HubMessage, HubServer, IssuedToken, ServerOptions, TokenRequest, UserModel};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const SETTLE_TIMEOUT: Duration = Duration::from_secs(90);
const POLL_INTERVAL: Duration = Duration::from_millis(500);

pub struct JupyterHub {
    http: reqwest::Client,
    api: Url,
    authorization: HeaderValue,
}

#[derive(Debug, Error)]
pub enum HubSetupError {
    #[error(
        "the hub URL `{0}` must be an http or https URL ending at the hub's base path, such as http://127.0.0.1:8000/jupyter/"
    )]
    InvalidUrl(Url),
    #[error(
        "the hub service token holds characters that cannot be sent in an HTTP header; generate it again"
    )]
    UnsendableToken,
}

enum StartReply {
    Started(ServerState),
    Refused(Refusal),
}

impl JupyterHub {
    pub fn new(
        http: reqwest::Client,
        hub_url: &Url,
        service_token: &SecretString,
    ) -> Result<Self, HubSetupError> {
        let invalid = || HubSetupError::InvalidUrl(hub_url.clone());
        if !matches!(hub_url.scheme(), "http" | "https") {
            return Err(invalid());
        }
        let mut api = hub_url.clone();
        api.path_segments_mut()
            .map_err(|()| invalid())?
            .pop_if_empty()
            .extend(["hub", "api", ""]);
        let mut authorization = HeaderValue::from_str(&format!("token {}", service_token.expose()))
            .map_err(|_| HubSetupError::UnsendableToken)?;
        authorization.set_sensitive(true);
        Ok(Self {
            http,
            api,
            authorization,
        })
    }

    fn call(&self, method: Method, segments: &[&str]) -> RequestBuilder {
        let mut url = self.api.clone();
        if let Ok(mut path) = url.path_segments_mut() {
            path.pop_if_empty().extend(segments);
        }
        self.http
            .request(method, url)
            .header(AUTHORIZATION, self.authorization.clone())
            .timeout(REQUEST_TIMEOUT)
    }

    async fn user(&self, user: &HubUserName) -> Result<UserModel, NotebookError> {
        let response = send(self.call(Method::GET, &["users", user.as_str()])).await?;
        if response.status() == StatusCode::OK {
            read_json(response).await
        } else {
            Err(Refusal::read(response).await.into_error(user))
        }
    }

    async fn request_start(
        &self,
        user: &HubUserName,
        spec: &ServerSpec,
    ) -> Result<StartReply, NotebookError> {
        let request = self
            .call(Method::POST, &["users", user.as_str(), "server"])
            .json(&ServerOptions::from(spec));
        let response = send(request).await?;
        match response.status() {
            StatusCode::CREATED => Ok(StartReply::Started(ServerState::Running)),
            StatusCode::ACCEPTED => Ok(StartReply::Started(ServerState::Starting)),
            StatusCode::BAD_REQUEST => Ok(StartReply::Refused(Refusal::read(response).await)),
            StatusCode::INTERNAL_SERVER_ERROR => Err(NotebookError::StartFailed(
                Refusal::read(response).await.message,
            )),
            _ => Err(Refusal::read(response).await.into_error(user)),
        }
    }

    async fn request_stop(&self, user: &HubUserName) -> Result<(), NotebookError> {
        let response = send(self.call(Method::DELETE, &["users", user.as_str(), "server"])).await?;
        match response.status() {
            StatusCode::NO_CONTENT | StatusCode::ACCEPTED | StatusCode::BAD_REQUEST => Ok(()),
            _ => Err(Refusal::read(response).await.into_error(user)),
        }
    }
}

#[async_trait]
impl NotebookRuntime for JupyterHub {
    async fn ensure_user(&self, user: &HubUserName) -> Result<(), NotebookError> {
        let response = send(self.call(Method::POST, &["users", user.as_str()])).await?;
        match response.status() {
            StatusCode::CREATED | StatusCode::CONFLICT => Ok(()),
            _ => Err(Refusal::read(response).await.into_error(user)),
        }
    }

    async fn start_server(
        &self,
        user: &HubUserName,
        spec: &ServerSpec,
    ) -> Result<ServerState, NotebookError> {
        let deadline = Instant::now() + SETTLE_TIMEOUT;
        loop {
            match self.user(user).await?.server() {
                HubServer::Ready => return Ok(ServerState::Running),
                HubServer::Spawning => return Ok(ServerState::Starting),
                HubServer::Stopping => {}
                HubServer::Absent => match self.request_start(user, spec).await? {
                    StartReply::Started(state) => return Ok(state),
                    StartReply::Refused(refusal) => {
                        if self.user(user).await?.server() == HubServer::Absent {
                            return Err(NotebookError::StartFailed(refusal.message));
                        }
                        continue;
                    }
                },
            }
            pause_until(deadline, || {
                format!(
                    "the previous server of `{user}` was still stopping after {} s",
                    SETTLE_TIMEOUT.as_secs()
                )
            })
            .await?;
        }
    }

    async fn stop_server(&self, user: &HubUserName) -> Result<(), NotebookError> {
        let deadline = Instant::now() + SETTLE_TIMEOUT;
        loop {
            match self.user(user).await?.server() {
                HubServer::Absent => return Ok(()),
                HubServer::Ready => self.request_stop(user).await?,
                HubServer::Spawning | HubServer::Stopping => {}
            }
            pause_until(deadline, || {
                format!(
                    "the server of `{user}` was still running {} s after it was asked to stop",
                    SETTLE_TIMEOUT.as_secs()
                )
            })
            .await?;
        }
    }

    async fn server_state(&self, user: &HubUserName) -> Result<ServerState, NotebookError> {
        Ok(self.user(user).await?.server().into())
    }

    async fn issue_token(
        &self,
        user: &HubUserName,
        lifetime_seconds: NonZeroU32,
    ) -> Result<HubToken, NotebookError> {
        let request = self
            .call(Method::POST, &["users", user.as_str(), "tokens"])
            .json(&TokenRequest::for_server_of(user, lifetime_seconds.get()));
        let response = send(request).await?;
        if !response.status().is_success() {
            let refusal = Refusal::read(response).await;
            if refusal.status == StatusCode::FORBIDDEN {
                self.user(user).await?;
            }
            return Err(refusal.into_error(user));
        }
        let issued: IssuedToken = read_json(response).await?;
        Ok(HubToken {
            id: HubTokenId::new(issued.id),
            secret: SecretText::new(issued.token),
        })
    }

    async fn revoke_token(
        &self,
        user: &HubUserName,
        token: &HubTokenId,
    ) -> Result<(), NotebookError> {
        let segments = ["users", user.as_str(), "tokens", token.as_str()];
        let response = send(self.call(Method::DELETE, &segments)).await?;
        match response.status() {
            StatusCode::NO_CONTENT => Ok(()),
            StatusCode::NOT_FOUND => self.user(user).await.map(drop),
            _ => Err(Refusal::read(response).await.into_error(user)),
        }
    }

    async fn last_activity(
        &self,
        user: &HubUserName,
    ) -> Result<Option<OffsetDateTime>, NotebookError> {
        Ok(self.user(user).await?.last_activity)
    }
}

struct Refusal {
    status: StatusCode,
    message: String,
}

impl Refusal {
    async fn read(response: Response) -> Self {
        let status = response.status();
        let message = response
            .json::<HubMessage>()
            .await
            .ok()
            .and_then(|reply| reply.message)
            .unwrap_or_else(|| {
                status
                    .canonical_reason()
                    .unwrap_or("no reason given")
                    .to_owned()
            });
        Self { status, message }
    }

    fn into_error(self, user: &HubUserName) -> NotebookError {
        let Self { status, message } = self;
        match status {
            StatusCode::NOT_FOUND => NotebookError::UserNotFound(user.clone()),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                NotebookError::Unavailable(format!(
                    "the hub refused REVA AI Studio's service token with {status}: {message}; check the token file and the scopes of the reva-studio role in jupyterhub_config.py"
                ))
            }
            _ => NotebookError::Unavailable(format!("the hub answered {status}: {message}")),
        }
    }
}

async fn send(request: RequestBuilder) -> Result<Response, NotebookError> {
    request
        .send()
        .await
        .map_err(|error| NotebookError::Unavailable(describe(&error)))
}

async fn read_json<T: DeserializeOwned>(response: Response) -> Result<T, NotebookError> {
    response.json().await.map_err(|error| {
        NotebookError::Unavailable(format!(
            "the hub's reply could not be read: {}",
            describe(&error)
        ))
    })
}

async fn pause_until(
    deadline: Instant,
    overdue: impl FnOnce() -> String,
) -> Result<(), NotebookError> {
    if Instant::now() + POLL_INTERVAL > deadline {
        return Err(NotebookError::Unavailable(overdue()));
    }
    sleep(POLL_INTERVAL).await;
    Ok(())
}

fn describe(error: &reqwest::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(inner) = cause {
        text.push_str(": ");
        text.push_str(&inner.to_string());
        cause = inner.source();
    }
    text
}

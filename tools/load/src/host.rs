use std::time::{Duration, Instant};

use futures::StreamExt;
use reqwest::header::{self, HeaderValue};
use reqwest::{RequestBuilder, Response, StatusCode};
use serde::Deserialize;
use serde_json::json;
use url::Url;

use crate::accounts::Account;
use crate::answer::{self, Progress};
use crate::events::{Event, EventStream};

pub const SIGN_IN_PATH: &str = "/api/auth/local/sign-in";
pub const CHAT_MODELS_PATH: &str = "/api/chat/models";
pub const CHAT_PATH: &str = "/api/chat/completions";
pub const LAB_OPEN_PATH: &str = "/api/notebooks/sessions";
pub const GATEWAY_PATH: &str = "/api/gateway/v1/chat/completions";

const SESSION_COOKIE: &str = "__Host-studio_session";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
const RETRY_WHEN_UNSAID: Duration = Duration::from_secs(1);
const LAB_ANSWER_TOKENS: u32 = 128;
const QUESTION: &str =
    "In two sentences, what is a tensor and why do neural networks store their weights in them?";

pub struct Host {
    http: reqwest::Client,
    sign_in: Url,
    chat_models: Url,
    chat: Url,
    lab_open: Url,
    gateway: Url,
}

pub struct Session {
    cookie: HeaderValue,
}

impl Session {
    pub(crate) fn from_cookie(cookie: HeaderValue) -> Self {
        Self { cookie }
    }
}

pub struct LabToken {
    bearer: HeaderValue,
}

#[derive(Debug)]
pub struct Answer {
    pub first_token: Duration,
    pub total: Duration,
    pub queue_wait: Option<Duration>,
}

#[derive(Debug, thiserror::Error)]
pub enum HostError {
    #[error("the load tool's HTTP client could not be built: {0}")]
    Client(#[from] reqwest::Error),
    #[error("{path} cannot be joined to the host address {host}: {source}")]
    Address {
        host: Url,
        path: &'static str,
        source: url::ParseError,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error("{path} did not answer: {source}")]
    Unreachable {
        path: &'static str,
        source: reqwest::Error,
    },
    #[error("{path} answered {status} ({code})")]
    Refused {
        path: &'static str,
        status: StatusCode,
        code: String,
    },
    #[error("{path} answered without the {SESSION_COOKIE} cookie")]
    NoSessionCookie { path: &'static str },
    #[error("{path} sent a body the load tool cannot read: {reason}")]
    Unreadable { path: &'static str, reason: String },
    #[error("{path} lists no chat model; enable one before running a load test")]
    NoModel { path: &'static str },
    #[error("{path} reported an error while streaming: {message}")]
    StreamError { path: &'static str, message: String },
    #[error("{path} finished the answer without sending a token")]
    NoTokens { path: &'static str },
    #[error("{path} closed the stream before the answer finished")]
    StreamCut { path: &'static str },
    #[error("{path} kept the request queued past the {}-second request limit", REQUEST_TIMEOUT.as_secs())]
    QueuedTooLong { path: &'static str },
}

impl Failure {
    pub fn absent_route(&self) -> Option<&'static str> {
        match self {
            Self::Refused { path, status, code }
                if *status == StatusCode::NOT_FOUND && code == "not_found" =>
            {
                Some(path)
            }
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct Problem {
    code: String,
}

#[derive(Deserialize)]
struct ModelList {
    models: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    id: String,
}

#[derive(Deserialize)]
struct LabSession {
    lab_token: String,
}

impl Host {
    pub fn new(base: &Url) -> Result<Self, HostError> {
        let join = |path: &'static str| {
            base.join(path).map_err(|source| HostError::Address {
                host: base.clone(),
                path,
                source,
            })
        };
        Ok(Self {
            http: reqwest::Client::builder()
                .connect_timeout(CONNECT_TIMEOUT)
                .timeout(REQUEST_TIMEOUT)
                .build()?,
            sign_in: join(SIGN_IN_PATH)?,
            chat_models: join(CHAT_MODELS_PATH)?,
            chat: join(CHAT_PATH)?,
            lab_open: join(LAB_OPEN_PATH)?,
            gateway: join(GATEWAY_PATH)?,
        })
    }

    pub async fn sign_in(&self, account: &Account) -> Result<Session, Failure> {
        let request = self.http.post(self.sign_in.clone()).json(&json!({
            "username": account.username,
            "password": account.password.expose(),
        }));
        let response = send(SIGN_IN_PATH, request).await?;
        session_cookie(&response)
            .map(|cookie| Session { cookie })
            .ok_or(Failure::NoSessionCookie { path: SIGN_IN_PATH })
    }

    pub async fn chat_model(&self, session: &Session) -> Result<String, Failure> {
        let request = self
            .http
            .get(self.chat_models.clone())
            .header(header::COOKIE, session.cookie.clone());
        let list: ModelList =
            read_json(CHAT_MODELS_PATH, send(CHAT_MODELS_PATH, request).await?).await?;
        list.models
            .into_iter()
            .next()
            .map(|model| model.id)
            .ok_or(Failure::NoModel {
                path: CHAT_MODELS_PATH,
            })
    }

    pub async fn ask(&self, session: &Session, model: &str) -> Result<Answer, Failure> {
        let started = Instant::now();
        let request = self
            .http
            .post(self.chat.clone())
            .header(header::COOKIE, session.cookie.clone())
            .json(&json!({
                "model": model,
                "messages": [{ "role": "user", "content": QUESTION }],
            }));
        let response = send(CHAT_PATH, request).await?;
        let first_token = read_answer(CHAT_PATH, response, started, answer::chat).await?;
        Ok(Answer {
            first_token,
            total: started.elapsed(),
            queue_wait: None,
        })
    }

    pub async fn open_lab(&self, session: &Session, lab: &str) -> Result<LabToken, Failure> {
        let request = self
            .http
            .post(self.lab_open.clone())
            .header(header::COOKIE, session.cookie.clone())
            .json(&json!({ "lab_id": lab }));
        let opened: LabSession =
            read_json(LAB_OPEN_PATH, send(LAB_OPEN_PATH, request).await?).await?;
        let mut bearer =
            HeaderValue::from_str(&format!("Bearer {}", opened.lab_token)).map_err(|_| {
                Failure::Unreadable {
                    path: LAB_OPEN_PATH,
                    reason: "the lab token holds characters a header cannot carry".to_owned(),
                }
            })?;
        bearer.set_sensitive(true);
        Ok(LabToken { bearer })
    }

    pub async fn ask_lab(&self, token: &LabToken, model: &str) -> Result<Answer, Failure> {
        let started = Instant::now();
        loop {
            let queue_wait = started.elapsed();
            let request = self
                .http
                .post(self.gateway.clone())
                .header(header::AUTHORIZATION, token.bearer.clone())
                .json(&json!({
                    "model": model,
                    "messages": [{ "role": "user", "content": QUESTION }],
                    "max_tokens": LAB_ANSWER_TOKENS,
                    "stream": true,
                }));
            let response = request
                .send()
                .await
                .map_err(|source| Failure::Unreachable {
                    path: GATEWAY_PATH,
                    source,
                })?;
            if response.status() == StatusCode::TOO_MANY_REQUESTS {
                let wait = retry_after(&response);
                if started.elapsed().saturating_add(wait) > REQUEST_TIMEOUT {
                    return Err(Failure::QueuedTooLong { path: GATEWAY_PATH });
                }
                tokio::time::sleep(wait).await;
                continue;
            }
            let response = accepted(GATEWAY_PATH, response).await?;
            let first_token = read_answer(GATEWAY_PATH, response, started, answer::gateway).await?;
            return Ok(Answer {
                first_token,
                total: started.elapsed(),
                queue_wait: Some(queue_wait),
            });
        }
    }
}

async fn send(path: &'static str, request: RequestBuilder) -> Result<Response, Failure> {
    let response = request
        .send()
        .await
        .map_err(|source| Failure::Unreachable { path, source })?;
    accepted(path, response).await
}

async fn accepted(path: &'static str, response: Response) -> Result<Response, Failure> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let code = response
        .json::<Problem>()
        .await
        .map_or_else(|_| "no problem code".to_owned(), |problem| problem.code);
    Err(Failure::Refused { path, status, code })
}

async fn read_json<T: for<'de> Deserialize<'de>>(
    path: &'static str,
    response: Response,
) -> Result<T, Failure> {
    response.json().await.map_err(|error| Failure::Unreadable {
        path,
        reason: error.to_string(),
    })
}

async fn read_answer(
    path: &'static str,
    response: Response,
    started: Instant,
    progress: fn(&Event) -> Progress,
) -> Result<Duration, Failure> {
    let mut chunks = response.bytes_stream();
    let mut events = EventStream::default();
    let mut first_token = None;
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk.map_err(|source| Failure::Unreachable { path, source })?;
        for event in events.push(&chunk) {
            match progress(&event) {
                Progress::Token => {
                    first_token.get_or_insert_with(|| started.elapsed());
                }
                Progress::Finished => return first_token.ok_or(Failure::NoTokens { path }),
                Progress::Failed(message) => return Err(Failure::StreamError { path, message }),
                Progress::Other => {}
            }
        }
    }
    Err(Failure::StreamCut { path })
}

fn session_cookie(response: &Response) -> Option<HeaderValue> {
    let pair = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .filter_map(|value| value.split(';').next())
        .find(|pair| {
            pair.split_once('=')
                .is_some_and(|(name, value)| name.trim() == SESSION_COOKIE && !value.is_empty())
        })?;
    let mut cookie = HeaderValue::from_str(pair.trim()).ok()?;
    cookie.set_sensitive(true);
    Some(cookie)
}

fn retry_after(response: &Response) -> Duration {
    response
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map_or(RETRY_WHEN_UNSAID, Duration::from_secs)
}

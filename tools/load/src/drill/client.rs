use std::time::{Duration, Instant};

use reqwest::header::{self, HeaderValue};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use url::Url;

use crate::accounts::Account;
use crate::host::{HostError, SIGN_IN_PATH};

const SESSION_COOKIE: &str = "__Host-studio_session";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

pub struct Client {
    http: reqwest::Client,
    base: Url,
}

#[derive(Clone)]
pub struct Agent {
    pub username: String,
    cookie: HeaderValue,
}

#[derive(Debug, Clone)]
pub struct Outcome {
    pub status: u16,
    pub code: Option<String>,
    pub body: Value,
    pub elapsed: Duration,
}

impl Outcome {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn reason(&self) -> String {
        match (&self.code, self.status) {
            (_, 0) => "unreachable".to_owned(),
            (Some(code), status) => format!("{status} {code}"),
            (None, status) => format!("{status}"),
        }
    }
}

impl Agent {
    pub(crate) fn cookie(&self) -> HeaderValue {
        self.cookie.clone()
    }
}

impl Client {
    pub fn new(base: &Url) -> Result<Self, HostError> {
        Ok(Self {
            http: reqwest::Client::builder()
                .connect_timeout(CONNECT_TIMEOUT)
                .timeout(REQUEST_TIMEOUT)
                .build()?,
            base: base.clone(),
        })
    }

    pub async fn sign_in(&self, account: &Account) -> Result<Agent, Outcome> {
        let started = Instant::now();
        let url = self.url(SIGN_IN_PATH);
        let sent = self
            .http
            .post(url)
            .json(&json!({
                "username": account.username,
                "password": account.password.expose(),
            }))
            .send()
            .await;
        let Ok(response) = sent else {
            return Err(unreachable(started));
        };
        let cookie = session_cookie(&response);
        let status = response.status();
        match cookie {
            Some(cookie) if status.is_success() => Ok(Agent {
                username: account.username.clone(),
                cookie,
            }),
            _ => Err(read(status, response, started).await),
        }
    }

    pub async fn call(
        &self,
        agent: &Agent,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Outcome {
        let started = Instant::now();
        let mut request = self
            .http
            .request(method, self.url(path))
            .header(header::COOKIE, agent.cookie.clone());
        if let Some(body) = body {
            request = request.json(body);
        }
        match request.send().await {
            Ok(response) => read(response.status(), response, started).await,
            Err(_) => unreachable(started),
        }
    }

    fn url(&self, path: &str) -> Url {
        let mut url = self.base.clone();
        match path.split_once('?') {
            Some((route, query)) => {
                url.set_path(route);
                url.set_query(Some(query));
            }
            None => url.set_path(path),
        }
        url
    }
}

fn unreachable(started: Instant) -> Outcome {
    Outcome {
        status: 0,
        code: None,
        body: Value::Null,
        elapsed: started.elapsed(),
    }
}

async fn read(status: StatusCode, response: reqwest::Response, started: Instant) -> Outcome {
    let bytes = response.bytes().await.unwrap_or_default();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let code = if status.is_success() {
        None
    } else {
        Some(
            body.get("code")
                .and_then(Value::as_str)
                .unwrap_or("no problem code")
                .to_owned(),
        )
    };
    Outcome {
        status: status.as_u16(),
        code,
        body,
        elapsed: started.elapsed(),
    }
}

fn session_cookie(response: &reqwest::Response) -> Option<HeaderValue> {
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

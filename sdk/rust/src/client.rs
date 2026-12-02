use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::token::{KeySet, Persona};

const API: &str = "/api/extensions/v1";
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub key: String,
    pub value: Value,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub display_name: String,
    pub email: String,
    pub persona: Persona,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub status: String,
    pub protocol: String,
    pub installation_id: String,
}

#[derive(Deserialize)]
struct EventAccepted {
    id: String,
}

#[derive(Deserialize)]
struct Problem {
    code: String,
    message: String,
}

#[derive(Debug, thiserror::Error)]
pub enum HostError {
    #[error("the host could not be reached: {0}")]
    Unreachable(#[from] reqwest::Error),
    #[error("the host answered {status} {code}: {message}")]
    Refused {
        status: StatusCode,
        code: String,
        message: String,
    },
}

#[derive(Clone, Debug)]
pub struct HostClient {
    host_url: String,
    token: String,
    http: reqwest::Client,
}

impl HostClient {
    pub fn new(host_url: &str, installation_token: &str) -> Result<Self, HostError> {
        Ok(Self {
            host_url: host_url.trim_end_matches('/').to_owned(),
            token: installation_token.to_owned(),
            http: reqwest::Client::builder().timeout(TIMEOUT).build()?,
        })
    }

    pub fn host_url(&self) -> &str {
        &self.host_url
    }

    pub async fn get_value(&self, key: &str) -> Result<Option<Entry>, HostError> {
        match self
            .call(Method::GET, &format!("{API}/kv/{key}"), None)
            .await
        {
            Ok(entry) => Ok(Some(entry)),
            Err(HostError::Refused { status, .. }) if status == StatusCode::NOT_FOUND => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub async fn put_value(&self, key: &str, value: Value) -> Result<Entry, HostError> {
        let body = json!({ "value": value });
        self.call(Method::PUT, &format!("{API}/kv/{key}"), Some(body))
            .await
    }

    pub async fn delete_value(&self, key: &str) -> Result<(), HostError> {
        self.send(Method::DELETE, &format!("{API}/kv/{key}"), None)
            .await
            .map(drop)
    }

    pub async fn publish_event(
        &self,
        event_type: &str,
        data: Map<String, Value>,
    ) -> Result<String, HostError> {
        let body = json!({ "type": event_type, "data": data });
        let accepted: EventAccepted = self
            .call(Method::POST, &format!("{API}/events"), Some(body))
            .await?;
        Ok(accepted.id)
    }

    pub async fn get_user(&self, user_id: &str) -> Result<User, HostError> {
        self.call(Method::GET, &format!("{API}/users/{user_id}"), None)
            .await
    }

    pub async fn get_health(&self) -> Result<Health, HostError> {
        self.call(Method::GET, &format!("{API}/health"), None).await
    }

    pub async fn get_signing_keys(&self) -> Result<KeySet, HostError> {
        self.call(Method::GET, "/.well-known/jwks.json", None).await
    }

    async fn call<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<T, HostError> {
        Ok(self.send(method, path, body).await?.json().await?)
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<reqwest::Response, HostError> {
        let mut request = self
            .http
            .request(method, format!("{}{path}", self.host_url))
            .bearer_auth(&self.token);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let problem = response.json::<Problem>().await.unwrap_or(Problem {
            code: "unexpected_answer".to_owned(),
            message: format!("the host answered {status} without an error body"),
        });
        Err(HostError::Refused {
            status,
            code: problem.code,
            message: problem.message,
        })
    }
}

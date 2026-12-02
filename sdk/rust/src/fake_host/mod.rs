mod api;

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};

use axum::http::{HeaderMap, HeaderName, HeaderValue};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::Ed25519KeyPair;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use uuid::Uuid;

use self::api::{HostState, Shared, SigningKey, lock};
use crate::caller::{Caller, TOKEN_LIFETIME_SECONDS};
use crate::delivery::{DELIVERY_ID, DELIVERY_SIGNATURE, DELIVERY_TIMESTAMP, signature_header};
use crate::host::EventPublication;
use crate::jws;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub extension_id: String,
    pub version: String,
    pub host_permissions: Vec<String>,
    pub callbacks: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct SignedDelivery {
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum FakeHostError {
    #[error("the fake host could not listen on 127.0.0.1: {0}")]
    Bind(#[source] std::io::Error),
    #[error("the fake host could not generate a key or a secret")]
    Randomness,
    #[error("the fake host could not encode a token or a delivery: {0}")]
    Encoding(#[source] serde_json::Error),
    #[error("the fake host could not format a time: {0}")]
    Time(#[source] time::error::Format),
    #[error("the fake host built a header value HTTP does not allow: {0}")]
    Header(#[source] axum::http::header::InvalidHeaderValue),
}

pub struct FakeHost {
    url: String,
    installation_token: String,
    webhook_secret: String,
    random: SystemRandom,
    state: Shared,
    server: JoinHandle<()>,
}

impl FakeHost {
    pub async fn start(approval: Approval) -> Result<Self, FakeHostError> {
        let random = SystemRandom::new();
        let installation_token = URL_SAFE_NO_PAD.encode(random_bytes(&random)?);
        let webhook_secret = hex::encode(random_bytes(&random)?);
        let state: Shared = Arc::new(Mutex::new(HostState {
            approval,
            installation_id: Uuid::new_v4(),
            installation_token: installation_token.clone(),
            signing_key: signing_key(&random, 1)?,
            retired_keys: Vec::new(),
            key_set_requests: 0,
            entries: BTreeMap::new(),
            schedules: BTreeMap::new(),
            published: Vec::new(),
        }));
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(FakeHostError::Bind)?;
        let address = listener.local_addr().map_err(FakeHostError::Bind)?;
        let app = api::routes(Arc::clone(&state));
        let server = tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, app).await {
                eprintln!("the fake host stopped serving: {error}");
            }
        });
        Ok(Self {
            url: format!("http://{address}"),
            installation_token,
            webhook_secret,
            random,
            state,
            server,
        })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn installation_token(&self) -> &str {
        &self.installation_token
    }

    pub fn webhook_secret(&self) -> &str {
        &self.webhook_secret
    }

    pub fn request_token(
        &self,
        caller: &Caller,
        now: OffsetDateTime,
    ) -> Result<String, FakeHostError> {
        let host = lock(&self.state);
        let issued_at = now.unix_timestamp();
        let claims = json!({
            "iss": self.url,
            "aud": host.approval.extension_id,
            "sub": caller.user_id,
            "persona": caller.persona,
            "permissions": caller.permissions,
            "request_id": caller.request_id,
            "iat": issued_at,
            "exp": issued_at.saturating_add(TOKEN_LIFETIME_SECONDS),
        });
        jws::sign(&host.signing_key.pair, &host.signing_key.kid, &claims)
            .map_err(FakeHostError::Encoding)
    }

    pub fn delivery(
        &self,
        event_type: &str,
        data: &Map<String, Value>,
        now: OffsetDateTime,
    ) -> Result<SignedDelivery, FakeHostError> {
        let id = Uuid::new_v4().to_string();
        let body = serde_json::to_vec(&json!({
            "id": id,
            "type": event_type,
            "occurred_at": now.format(&Rfc3339).map_err(FakeHostError::Time)?,
            "data": data,
        }))
        .map_err(FakeHostError::Encoding)?;
        let timestamp = now.unix_timestamp();
        let signature = signature_header([&self.webhook_secret], timestamp, &body);
        let mut headers = HeaderMap::new();
        headers.insert(HeaderName::from_static(DELIVERY_ID), header_value(&id)?);
        headers.insert(
            HeaderName::from_static(DELIVERY_TIMESTAMP),
            HeaderValue::from(timestamp),
        );
        headers.insert(
            HeaderName::from_static(DELIVERY_SIGNATURE),
            header_value(&signature)?,
        );
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        Ok(SignedDelivery { headers, body })
    }

    pub fn rotate_key(&self) -> Result<(), FakeHostError> {
        let mut host = lock(&self.state);
        let number = host.retired_keys.len().saturating_add(2);
        let retired = std::mem::replace(&mut host.signing_key, signing_key(&self.random, number)?);
        host.retired_keys.push(retired);
        Ok(())
    }

    pub fn key_set_requests(&self) -> usize {
        lock(&self.state).key_set_requests
    }

    pub fn published_events(&self) -> Vec<EventPublication> {
        lock(&self.state).published.clone()
    }
}

impl Drop for FakeHost {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn random_bytes(random: &SystemRandom) -> Result<[u8; 32], FakeHostError> {
    let mut bytes = [0; 32];
    random
        .fill(&mut bytes)
        .map_err(|_| FakeHostError::Randomness)?;
    Ok(bytes)
}

fn signing_key(random: &SystemRandom, number: usize) -> Result<SigningKey, FakeHostError> {
    let document = Ed25519KeyPair::generate_pkcs8(random).map_err(|_| FakeHostError::Randomness)?;
    let pair =
        Ed25519KeyPair::from_pkcs8(document.as_ref()).map_err(|_| FakeHostError::Randomness)?;
    Ok(SigningKey {
        kid: format!("fake-host-{number}"),
        pair,
    })
}

fn header_value(text: &str) -> Result<HeaderValue, FakeHostError> {
    HeaderValue::from_str(text).map_err(FakeHostError::Header)
}

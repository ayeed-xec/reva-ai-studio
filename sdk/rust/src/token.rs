use std::sync::{Mutex, PoisonError};

use axum::http::HeaderMap;
use axum::http::header::AUTHORIZATION;
use time::{Duration, OffsetDateTime};

use crate::caller::{Caller, caller_from_claims};
use crate::host::{HostClient, HostError, Jwk, JwkSet};
use crate::jws::SignedToken;

const KEY_SET_REFETCH_INTERVAL: Duration = Duration::seconds(30);

#[derive(Debug, thiserror::Error)]
pub enum TokenError {
    #[error("the request token is not a well-formed signed token")]
    Malformed,
    #[error("the request token is signed with {0}; only EdDSA is accepted")]
    UnsupportedAlgorithm(String),
    #[error("the request token is signed with key `{0}`, which the host does not publish")]
    UnknownKey(String),
    #[error("the request token's signature does not match the host's key")]
    BadSignature,
    #[error("the request token was issued by a different host")]
    WrongIssuer,
    #[error("the request token was issued for a different extension")]
    WrongAudience,
    #[error("the request token's claims are missing or of the wrong type")]
    InvalidClaims,
    #[error("the request token lives longer than 60 seconds")]
    LifetimeTooLong,
    #[error("the request token is not valid yet; check the clocks of the host and the extension")]
    NotYetValid,
    #[error("the request token has expired; retry the request")]
    Expired,
    #[error("the host's key set could not be fetched: {0}")]
    KeySetUnavailable(#[source] HostError),
}

impl TokenError {
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Malformed => "malformed",
            Self::UnsupportedAlgorithm(_) => "unsupported_algorithm",
            Self::UnknownKey(_) => "unknown_key",
            Self::BadSignature => "bad_signature",
            Self::WrongIssuer => "wrong_issuer",
            Self::WrongAudience => "wrong_audience",
            Self::InvalidClaims => "invalid_claims",
            Self::LifetimeTooLong => "lifetime_too_long",
            Self::NotYetValid => "not_yet_valid",
            Self::Expired => "expired",
            Self::KeySetUnavailable(_) => "key_set_unavailable",
        }
    }
}

pub fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

enum KeySource {
    Fixed(Vec<Jwk>),
    Host {
        client: HostClient,
        cache: Mutex<KeyCache>,
    },
}

#[derive(Default)]
struct KeyCache {
    keys: Vec<Jwk>,
    fetched_at: Option<OffsetDateTime>,
}

pub struct RequestTokenVerifier {
    issuer: String,
    audience: String,
    keys: KeySource,
}

impl RequestTokenVerifier {
    pub fn new(host: HostClient, extension_id: impl Into<String>) -> Self {
        Self {
            issuer: host.host_url().to_owned(),
            audience: extension_id.into(),
            keys: KeySource::Host {
                client: host,
                cache: Mutex::default(),
            },
        }
    }

    pub fn with_keys(
        issuer: impl Into<String>,
        extension_id: impl Into<String>,
        keys: JwkSet,
    ) -> Self {
        Self {
            issuer: issuer.into(),
            audience: extension_id.into(),
            keys: KeySource::Fixed(keys.keys),
        }
    }

    pub async fn verify(&self, token: &str, now: OffsetDateTime) -> Result<Caller, TokenError> {
        let signed = SignedToken::parse(token)?;
        let key = self.key(signed.key_id()?, now).await?;
        signed.verify_signature(&key)?;
        caller_from_claims(signed.into_claims(), &self.issuer, &self.audience, now)
    }

    async fn key(&self, kid: &str, now: OffsetDateTime) -> Result<Jwk, TokenError> {
        let unknown = || TokenError::UnknownKey(kid.to_owned());
        match &self.keys {
            KeySource::Fixed(keys) => find(keys, kid).ok_or_else(unknown),
            KeySource::Host { client, cache } => {
                {
                    let mut cache = cache.lock().unwrap_or_else(PoisonError::into_inner);
                    if let Some(key) = find(&cache.keys, kid) {
                        return Ok(key);
                    }
                    let due = cache
                        .fetched_at
                        .is_none_or(|fetched| now - fetched >= KEY_SET_REFETCH_INTERVAL);
                    if !due {
                        return Err(unknown());
                    }
                    cache.fetched_at = Some(now);
                }
                let fetched = client
                    .get_jwks()
                    .await
                    .map_err(TokenError::KeySetUnavailable)?;
                let key = find(&fetched.keys, kid);
                cache.lock().unwrap_or_else(PoisonError::into_inner).keys = fetched.keys;
                key.ok_or_else(unknown)
            }
        }
    }
}

fn find(keys: &[Jwk], kid: &str) -> Option<Jwk> {
    keys.iter().find(|key| key.kid == kid).cloned()
}

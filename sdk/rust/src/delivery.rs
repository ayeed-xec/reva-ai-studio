use axum::http::HeaderMap;
use ring::hmac;
use serde::Deserialize;
use serde_json::{Map, Value};
use time::OffsetDateTime;

pub const DELIVERY_ID: &str = "studio-delivery-id";
pub const DELIVERY_TIMESTAMP: &str = "studio-delivery-timestamp";
pub const DELIVERY_SIGNATURE: &str = "studio-delivery-signature";

const REPLAY_WINDOW_SECONDS: u64 = 300;
const SCHEME: &str = "v1=";

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum DeliveryError {
    #[error("the delivery has no {0} header")]
    MissingHeader(&'static str),
    #[error("the delivery timestamp is not a whole number of seconds")]
    MalformedTimestamp,
    #[error(
        "the delivery was signed more than 300 seconds from now; check the clocks or it is a replay"
    )]
    TimestampOutOfRange,
    #[error("no delivery signature matches the webhook secret")]
    BadSignature,
    #[error("the delivery body is not an object with id, type, occurred_at and data")]
    MalformedBody,
    #[error("the delivery id header does not match the id in the body")]
    IdMismatch,
}

impl DeliveryError {
    pub fn reason(&self) -> &'static str {
        match self {
            Self::MissingHeader(_) => "missing_header",
            Self::MalformedTimestamp => "malformed_timestamp",
            Self::TimestampOutOfRange => "timestamp_out_of_range",
            Self::BadSignature => "bad_signature",
            Self::MalformedBody => "malformed_body",
            Self::IdMismatch => "id_mismatch",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Delivery {
    pub id: String,
    pub event_type: String,
    pub occurred_at: OffsetDateTime,
    pub data: Map<String, Value>,
}

#[derive(Deserialize)]
struct Body {
    id: String,
    #[serde(rename = "type")]
    event_type: String,
    #[serde(with = "time::serde::rfc3339")]
    occurred_at: OffsetDateTime,
    data: Map<String, Value>,
}

pub struct DeliveryVerifier {
    keys: Vec<hmac::Key>,
}

impl DeliveryVerifier {
    pub fn new<S: AsRef<[u8]>>(secrets: impl IntoIterator<Item = S>) -> Self {
        Self {
            keys: secrets
                .into_iter()
                .map(|secret| hmac::Key::new(hmac::HMAC_SHA256, secret.as_ref()))
                .collect(),
        }
    }

    pub fn from_setting(webhook_secret: &str) -> Self {
        Self::new(webhook_secret.split_whitespace())
    }

    pub fn verify(
        &self,
        headers: &HeaderMap,
        body: &[u8],
        now: OffsetDateTime,
    ) -> Result<Delivery, DeliveryError> {
        let id = header(headers, DELIVERY_ID)?;
        let timestamp = header(headers, DELIVERY_TIMESTAMP)?;
        let signatures = header(headers, DELIVERY_SIGNATURE)?;
        let signed_at: i64 = timestamp
            .parse()
            .map_err(|_| DeliveryError::MalformedTimestamp)?;
        if now.unix_timestamp().abs_diff(signed_at) > REPLAY_WINDOW_SECONDS {
            return Err(DeliveryError::TimestampOutOfRange);
        }
        let message = signed_message(timestamp, body);
        let matches = signatures
            .split_whitespace()
            .filter_map(|signature| hex::decode(signature.strip_prefix(SCHEME)?).ok())
            .any(|tag| {
                self.keys
                    .iter()
                    .any(|key| hmac::verify(key, &message, &tag).is_ok())
            });
        if !matches {
            return Err(DeliveryError::BadSignature);
        }
        let body: Body = serde_json::from_slice(body).map_err(|_| DeliveryError::MalformedBody)?;
        if body.id != id {
            return Err(DeliveryError::IdMismatch);
        }
        Ok(Delivery {
            id: body.id,
            event_type: body.event_type,
            occurred_at: body.occurred_at,
            data: body.data,
        })
    }
}

pub fn signature_header<S: AsRef<[u8]>>(
    secrets: impl IntoIterator<Item = S>,
    timestamp: i64,
    body: &[u8],
) -> String {
    let message = signed_message(&timestamp.to_string(), body);
    secrets
        .into_iter()
        .map(|secret| {
            let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_ref());
            format!("{SCHEME}{}", hex::encode(hmac::sign(&key, &message)))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn header<'a>(headers: &'a HeaderMap, name: &'static str) -> Result<&'a str, DeliveryError> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .ok_or(DeliveryError::MissingHeader(name))
}

fn signed_message(timestamp: &str, body: &[u8]) -> Vec<u8> {
    [timestamp.as_bytes(), b".", body].concat()
}

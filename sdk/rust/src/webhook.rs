use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use ring::hmac;
use serde::Deserialize;
use serde_json::{Map, Value};

pub const TOLERANCE_SECONDS: i64 = 300;
pub const TIMESTAMP_HEADER: &str = "Studio-Webhook-Timestamp";
pub const SIGNATURE_HEADER: &str = "Studio-Webhook-Signature";

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WebhookRejection {
    #[error("the webhook is missing its timestamp or signature header")]
    MissingHeader,
    #[error("the webhook's timestamp or signature header is malformed")]
    MalformedHeader,
    #[error("the webhook was signed more than five minutes away from now")]
    TimestampOutsideTolerance,
    #[error("the webhook's signature does not match its body")]
    BadSignature,
    #[error("the webhook body is not an event envelope")]
    MalformedBody,
    #[error("the webhook's event was already handled")]
    Replayed,
}

impl WebhookRejection {
    pub fn code(self) -> &'static str {
        match self {
            Self::MissingHeader => "missing_header",
            Self::MalformedHeader => "malformed_header",
            Self::TimestampOutsideTolerance => "timestamp_outside_tolerance",
            Self::BadSignature => "bad_signature",
            Self::MalformedBody => "malformed_body",
            Self::Replayed => "replayed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Delivery {
    pub id: String,
    #[serde(rename = "type")]
    pub event_type: String,
    pub occurred_at: String,
    pub installation_id: String,
    pub data: Map<String, Value>,
    #[serde(skip)]
    pub timestamp: i64,
}

pub fn webhook_signature(secret: &str, timestamp: i64, body: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let mut context = hmac::Context::with_key(&key);
    context.update(format!("{timestamp}.").as_bytes());
    context.update(body);
    format!("v1={}", hex::encode(context.sign()))
}

#[derive(Debug)]
pub struct WebhookReceiver {
    key: hmac::Key,
    handled: Mutex<HashMap<String, i64>>,
}

impl WebhookReceiver {
    pub fn new(secret: &str) -> Self {
        Self {
            key: hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()),
            handled: Mutex::new(HashMap::new()),
        }
    }

    pub fn verify(
        &self,
        timestamp_header: Option<&str>,
        signature_header: Option<&str>,
        body: &[u8],
        now: i64,
    ) -> Result<Delivery, WebhookRejection> {
        let (Some(timestamp_text), Some(signature_text)) = (timestamp_header, signature_header)
        else {
            return Err(WebhookRejection::MissingHeader);
        };
        let candidates: Vec<Vec<u8>> = signature_text
            .split(',')
            .filter_map(|entry| entry.trim().strip_prefix("v1="))
            .filter(|digest| digest.len() == 64 && digest.bytes().all(is_lower_hex))
            .filter_map(|digest| hex::decode(digest).ok())
            .collect();
        let timestamp = timestamp_text
            .bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| timestamp_text.parse::<i64>().ok())
            .flatten()
            .filter(|_| !candidates.is_empty())
            .ok_or(WebhookRejection::MalformedHeader)?;
        if now.abs_diff(timestamp) > TOLERANCE_SECONDS.unsigned_abs() {
            return Err(WebhookRejection::TimestampOutsideTolerance);
        }
        let mut signed_payload = format!("{timestamp}.").into_bytes();
        signed_payload.extend_from_slice(body);
        if !candidates
            .iter()
            .any(|tag| hmac::verify(&self.key, &signed_payload, tag).is_ok())
        {
            return Err(WebhookRejection::BadSignature);
        }
        let mut delivery: Delivery =
            serde_json::from_slice(body).map_err(|_| WebhookRejection::MalformedBody)?;
        delivery.timestamp = timestamp;
        let mut handled = self.handled.lock().unwrap_or_else(PoisonError::into_inner);
        handled.retain(|_, expiry| *expiry >= now);
        if handled.contains_key(&delivery.id) {
            return Err(WebhookRejection::Replayed);
        }
        handled.insert(
            delivery.id.clone(),
            timestamp.saturating_add(TOLERANCE_SECONDS),
        );
        Ok(delivery)
    }

    pub fn release(&self, delivery: &Delivery) {
        self.handled
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&delivery.id);
    }

    pub fn mark_handled(&self, delivery: &Delivery) {
        self.handled
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                delivery.id.clone(),
                delivery.timestamp.saturating_add(TOLERANCE_SECONDS),
            );
    }
}

fn is_lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
}

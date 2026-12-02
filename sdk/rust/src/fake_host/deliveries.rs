use hyper::StatusCode;
use hyper::header::CONTENT_TYPE;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{FakeHostError, Reply, Shared, locked, now_seconds, rfc3339};
use crate::webhook::{SIGNATURE_HEADER, TIMESTAMP_HEADER, webhook_signature};

impl Shared {
    pub(super) async fn deliver(
        &self,
        event_type: &str,
        data: Map<String, Value>,
    ) -> Result<StatusCode, FakeHostError> {
        let subscription = self
            .manifest
            .events
            .iter()
            .find(|subscription| subscription.event == event_type)
            .ok_or_else(|| {
                FakeHostError::NotDeclared(format!(
                    "{} does not subscribe to {event_type}.",
                    self.manifest.id
                ))
            })?;
        Ok(self.post_signed(&subscription.path, event_type, data).await)
    }

    pub(super) async fn trigger(&self, name: &str) -> Result<StatusCode, FakeHostError> {
        let schedule = self
            .manifest
            .schedules
            .iter()
            .find(|schedule| schedule.name == name)
            .ok_or_else(|| {
                FakeHostError::NotDeclared(format!(
                    "{} has no schedule named {name}.",
                    self.manifest.id
                ))
            })?;
        let mut data = Map::new();
        data.insert("scheduled_for".to_owned(), Value::String(rfc3339()));
        Ok(self
            .post_signed(&schedule.path, &format!("schedule.{name}"), data)
            .await)
    }

    async fn post_signed(
        &self,
        path: &str,
        event_type: &str,
        data: Map<String, Value>,
    ) -> StatusCode {
        let envelope = json!({
            "id": Uuid::new_v4().to_string(),
            "type": event_type,
            "occurred_at": rfc3339(),
            "installation_id": self.installation_id,
            "data": data,
        });
        let body = serde_json::to_vec(&envelope).unwrap_or_default();
        let timestamp = now_seconds();
        let signature = webhook_signature(&locked(&self.webhook_secret), timestamp, &body);
        let base_url = locked(&self.base_url).clone();
        let request = self
            .http
            .post(format!("{base_url}{path}"))
            .header(CONTENT_TYPE, "application/json")
            .header(TIMESTAMP_HEADER, timestamp.to_string())
            .header(SIGNATURE_HEADER, signature)
            .body(body);
        match request.send().await {
            Ok(response) => response.status(),
            Err(_) => StatusCode::SERVICE_UNAVAILABLE,
        }
    }
}

pub(super) fn delivery_reply(result: Result<StatusCode, FakeHostError>) -> Reply {
    match result {
        Ok(status) => Reply::json(
            StatusCode::OK,
            &json!({ "extension_status": status.as_u16() }),
        ),
        Err(error) => Reply::problem(StatusCode::NOT_FOUND, "not_subscribed", &error.to_string()),
    }
}

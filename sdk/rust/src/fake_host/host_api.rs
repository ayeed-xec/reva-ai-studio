use hyper::body::Bytes;
use hyper::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{PublishedEvent, Reply, Shared, VALUE_LIMIT, locked, rfc3339};
use crate::client::Entry;

impl Shared {
    pub(super) fn api(&self, method: &Method, path: &str, body: &[u8]) -> Reply {
        if let Some(key) = path.strip_prefix("/kv/") {
            return self.key_value(method, key, body);
        }
        if method == Method::POST && path == "/events" {
            return self.publish(body);
        }
        if let Some(user_id) = path
            .strip_prefix("/users/")
            .filter(|_| method == Method::GET)
        {
            if !self
                .manifest
                .permissions
                .iter()
                .any(|permission| permission == "people.list_users")
            {
                return Reply::problem(
                    StatusCode::FORBIDDEN,
                    "permission_not_approved",
                    "Request people.list_users in plugin.json to look up people.",
                );
            }
            if user_id != self.user.id {
                return Reply::problem(
                    StatusCode::NOT_FOUND,
                    "user_not_found",
                    "No person has that id.",
                );
            }
            return Reply::json(StatusCode::OK, &self.user);
        }
        if method == Method::GET && path == "/health" {
            return Reply::json(
                StatusCode::OK,
                &json!({ "status": "ok", "protocol": "v1", "installation_id": self.installation_id }),
            );
        }
        Reply::problem(
            StatusCode::NOT_FOUND,
            "not_found",
            &format!("The host API has no {method} {path}."),
        )
    }

    fn key_value(&self, method: &Method, key: &str, body: &[u8]) -> Reply {
        let valid = (1..=200).contains(&key.len())
            && key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte));
        if !valid {
            return Reply::problem(
                StatusCode::BAD_REQUEST,
                "invalid_key",
                "Keys are 1 to 200 letters, digits, dots, underscores, colons or hyphens.",
            );
        }
        let mut store = locked(&self.store);
        match *method {
            Method::GET => store.get(key).map_or_else(
                || {
                    Reply::problem(
                        StatusCode::NOT_FOUND,
                        "key_not_found",
                        &format!("Nothing is stored under {key}."),
                    )
                },
                |entry| Reply::json(StatusCode::OK, entry),
            ),
            Method::DELETE => {
                store.remove(key);
                Reply {
                    status: StatusCode::NO_CONTENT,
                    content_type: "application/json".to_owned(),
                    body: Bytes::new(),
                }
            }
            Method::PUT => {
                let Some(value) = serde_json::from_slice::<Value>(body)
                    .ok()
                    .and_then(|mut request| request.get_mut("value").map(Value::take))
                else {
                    return Reply::problem(
                        StatusCode::BAD_REQUEST,
                        "invalid_body",
                        "Send {\"value\": ...}.",
                    );
                };
                if serde_json::to_vec(&value).map_or(0, |bytes| bytes.len()) > VALUE_LIMIT {
                    return Reply::problem(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "value_too_large",
                        "Values are limited to 64 KiB.",
                    );
                }
                let entry = Entry {
                    key: key.to_owned(),
                    value,
                    updated_at: rfc3339(),
                };
                let reply = Reply::json(StatusCode::OK, &entry);
                store.insert(key.to_owned(), entry);
                reply
            }
            _ => Reply::problem(
                StatusCode::NOT_FOUND,
                "not_found",
                &format!("The key-value store has no {method}."),
            ),
        }
    }

    fn publish(&self, body: &[u8]) -> Reply {
        let request: Value = serde_json::from_slice(body).unwrap_or_default();
        let (Some(event_type), Some(data)) = (
            request.get("type").and_then(Value::as_str),
            request.get("data").and_then(Value::as_object),
        ) else {
            return Reply::problem(
                StatusCode::BAD_REQUEST,
                "invalid_event",
                "Send {\"type\": \"<id>.<name>\", \"data\": {...}}.",
            );
        };
        if !event_type.starts_with(&format!("{}.", self.manifest.id)) {
            return Reply::problem(
                StatusCode::FORBIDDEN,
                "event_outside_namespace",
                &format!("Event types must start with {}.", self.manifest.id),
            );
        }
        let event = PublishedEvent {
            id: Uuid::new_v4().to_string(),
            event_type: event_type.to_owned(),
            data: data.clone(),
        };
        println!("Published {event_type}: {}", Value::Object(data.clone()));
        let reply = Reply::json(StatusCode::ACCEPTED, &json!({ "id": event.id }));
        locked(&self.published).push(event);
        reply
    }
}

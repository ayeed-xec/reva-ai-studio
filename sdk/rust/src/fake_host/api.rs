use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::Approval;
use crate::host::{
    EventPublication, Health, HealthProtocol, HealthStatus, Installation, Jwk, JwkAlg, JwkCrv,
    JwkKty, JwkSet, JwkUse, KvEntry, KvKeyPage, KvWrite, Problem, PublishedEvent, Schedule,
    ScheduleList, ScheduleRequest,
};
use crate::token::bearer_token;

const MAX_VALUE_BYTES: usize = 64 * 1024;
const DEFAULT_PAGE: usize = 100;
const CRON_FIRST_RUN: Duration = Duration::minutes(1);

pub(super) struct SigningKey {
    pub(super) kid: String,
    pub(super) pair: Ed25519KeyPair,
}

pub(super) struct HostState {
    pub(super) approval: Approval,
    pub(super) installation_id: Uuid,
    pub(super) installation_token: String,
    pub(super) signing_key: SigningKey,
    pub(super) retired_keys: Vec<SigningKey>,
    pub(super) key_set_requests: usize,
    pub(super) entries: BTreeMap<String, KvEntry>,
    pub(super) schedules: BTreeMap<Uuid, Schedule>,
    pub(super) published: Vec<EventPublication>,
}

pub(super) type Shared = Arc<Mutex<HostState>>;

pub(super) fn lock(state: &Shared) -> MutexGuard<'_, HostState> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn routes(state: Shared) -> Router {
    Router::new()
        .route("/.well-known/jwks.json", get(key_set))
        .route("/api/extensions/v1/health", get(health))
        .route("/api/extensions/v1/installation", get(installation))
        .route("/api/extensions/v1/kv", get(list_keys))
        .route(
            "/api/extensions/v1/kv/{key}",
            get(read_entry).put(write_entry).delete(delete_entry),
        )
        .route(
            "/api/extensions/v1/schedules",
            get(list_schedules).post(create_schedule),
        )
        .route(
            "/api/extensions/v1/schedules/{schedule_id}",
            delete(delete_schedule),
        )
        .route("/api/extensions/v1/events", post(publish_event))
        .with_state(state)
}

struct Refusal {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl Refusal {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let problem = Problem {
            code: self.code.to_owned(),
            message: self.message,
        };
        (self.status, Json(problem)).into_response()
    }
}

type Answer<T> = Result<T, Refusal>;

fn authorized<'a>(
    state: &'a Shared,
    headers: &HeaderMap,
    permission: Option<&str>,
) -> Answer<MutexGuard<'a, HostState>> {
    let host = lock(state);
    if bearer_token(headers) != Some(host.installation_token.as_str()) {
        return Err(Refusal::new(
            StatusCode::UNAUTHORIZED,
            "invalid_installation_token",
            "Send the installation token from STUDIO_INSTALLATION_TOKEN as a bearer token.",
        ));
    }
    if let Some(permission) = permission {
        if !host
            .approval
            .host_permissions
            .iter()
            .any(|held| held == permission)
        {
            return Err(Refusal::new(
                StatusCode::FORBIDDEN,
                "host_permission_required",
                format!(
                    "This call needs the {permission} host permission; request it in the manifest."
                ),
            ));
        }
    }
    Ok(host)
}

fn parsed<T: DeserializeOwned>(body: &[u8], expected: &str) -> Answer<T> {
    serde_json::from_slice(body).map_err(|_| {
        Refusal::new(
            StatusCode::BAD_REQUEST,
            "invalid_body",
            format!("Send {expected}."),
        )
    })
}

fn public_key(key: &SigningKey) -> Jwk {
    Jwk {
        alg: Some(JwkAlg::Eddsa),
        crv: JwkCrv::Ed25519,
        kid: key.kid.clone(),
        kty: JwkKty::Okp,
        r#use: Some(JwkUse::Sig),
        x: URL_SAFE_NO_PAD.encode(key.pair.public_key().as_ref()),
    }
}

async fn key_set(State(state): State<Shared>) -> Json<JwkSet> {
    let mut host = lock(&state);
    host.key_set_requests = host.key_set_requests.saturating_add(1);
    Json(JwkSet {
        keys: host
            .retired_keys
            .iter()
            .chain([&host.signing_key])
            .map(public_key)
            .collect(),
    })
}

async fn health(State(state): State<Shared>, headers: HeaderMap) -> Answer<Json<Health>> {
    drop(authorized(&state, &headers, None)?);
    Ok(Json(Health {
        protocol: HealthProtocol::V1,
        status: HealthStatus::Ok,
        time: OffsetDateTime::now_utc(),
    }))
}

async fn installation(
    State(state): State<Shared>,
    headers: HeaderMap,
) -> Answer<Json<Installation>> {
    let host = authorized(&state, &headers, None)?;
    Ok(Json(Installation {
        extension_id: host.approval.extension_id.clone(),
        host_permissions: host.approval.host_permissions.clone(),
        id: host.installation_id,
        installed_at: OffsetDateTime::now_utc(),
        version: host.approval.version.clone(),
    }))
}

#[derive(Deserialize)]
struct KeyQuery {
    prefix: Option<String>,
    after: Option<String>,
    limit: Option<usize>,
}

async fn list_keys(
    State(state): State<Shared>,
    headers: HeaderMap,
    Query(query): Query<KeyQuery>,
) -> Answer<Json<KvKeyPage>> {
    let host = authorized(&state, &headers, Some("kv.read"))?;
    let prefix = query.prefix.unwrap_or_default();
    let after = query.after.unwrap_or_default();
    let limit = query.limit.unwrap_or(DEFAULT_PAGE);
    let mut matching = host
        .entries
        .keys()
        .filter(|key| key.starts_with(&prefix) && **key > after)
        .cloned();
    let keys: Vec<String> = matching.by_ref().take(limit).collect();
    let next_after = matching.next().and(keys.last().cloned());
    Ok(Json(KvKeyPage { keys, next_after }))
}

async fn read_entry(
    State(state): State<Shared>,
    headers: HeaderMap,
    Path(key): Path<String>,
) -> Answer<Json<KvEntry>> {
    let host = authorized(&state, &headers, Some("kv.read"))?;
    host.entries.get(&key).cloned().map(Json).ok_or_else(|| {
        Refusal::new(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("No entry has the key {key}."),
        )
    })
}

fn valid_key(key: &str) -> bool {
    (1..=200).contains(&key.len())
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-'))
}

async fn write_entry(
    State(state): State<Shared>,
    headers: HeaderMap,
    Path(key): Path<String>,
    body: Bytes,
) -> Answer<Json<KvEntry>> {
    let mut host = authorized(&state, &headers, Some("kv.write"))?;
    if !valid_key(&key) {
        return Err(Refusal::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_key",
            "Keys are 1 to 200 letters, digits, dots, underscores, colons and hyphens.",
        ));
    }
    let write: KvWrite = parsed(&body, "a JSON object with a value")?;
    if serde_json::to_vec(&write.value).map_or(true, |encoded| encoded.len() > MAX_VALUE_BYTES) {
        return Err(Refusal::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "value_too_large",
            "Values are at most 64 KiB once encoded.",
        ));
    }
    let current = host.entries.get(&key).map_or(0, |entry| entry.version);
    if let Some(expected) = write.if_version.filter(|expected| *expected != current) {
        return Err(Refusal::new(
            StatusCode::CONFLICT,
            "version_conflict",
            format!("The entry is at version {current}, not {expected}. Read it again and retry."),
        ));
    }
    let entry = KvEntry {
        key: key.clone(),
        updated_at: OffsetDateTime::now_utc(),
        value: write.value,
        version: current.saturating_add(1),
    };
    host.entries.insert(key, entry.clone());
    Ok(Json(entry))
}

async fn delete_entry(
    State(state): State<Shared>,
    headers: HeaderMap,
    Path(key): Path<String>,
) -> Answer<StatusCode> {
    authorized(&state, &headers, Some("kv.write"))?
        .entries
        .remove(&key);
    Ok(StatusCode::NO_CONTENT)
}

async fn list_schedules(
    State(state): State<Shared>,
    headers: HeaderMap,
) -> Answer<Json<ScheduleList>> {
    let host = authorized(&state, &headers, Some("schedules.manage"))?;
    Ok(Json(ScheduleList {
        schedules: host.schedules.values().cloned().collect(),
    }))
}

async fn create_schedule(
    State(state): State<Shared>,
    headers: HeaderMap,
    body: Bytes,
) -> Answer<(StatusCode, Json<Schedule>)> {
    let mut host = authorized(&state, &headers, Some("schedules.manage"))?;
    let request: ScheduleRequest = parsed(&body, "a JSON object with a callback name")?;
    if !host.approval.callbacks.contains(&request.callback) {
        return Err(Refusal::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "unknown_callback",
            format!(
                "The manifest declares no callback named {}.",
                request.callback
            ),
        ));
    }
    let first_run = match (&request.cron, request.delay_seconds) {
        (Some(_), None) => CRON_FIRST_RUN,
        (None, Some(delay)) => Duration::seconds(i64::from(delay)),
        _ => {
            return Err(Refusal::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_schedule",
                "Give exactly one of cron and delay_seconds.",
            ));
        }
    };
    let now = OffsetDateTime::now_utc();
    let schedule = Schedule {
        callback: request.callback,
        created_at: now,
        cron: request.cron,
        id: Uuid::new_v4(),
        next_run_at: now.saturating_add(first_run),
        payload: request.payload.unwrap_or_default(),
    };
    host.schedules.insert(schedule.id, schedule.clone());
    Ok((StatusCode::CREATED, Json(schedule)))
}

async fn delete_schedule(
    State(state): State<Shared>,
    headers: HeaderMap,
    Path(schedule_id): Path<Uuid>,
) -> Answer<StatusCode> {
    let mut host = authorized(&state, &headers, Some("schedules.manage"))?;
    match host.schedules.remove(&schedule_id) {
        Some(_) => Ok(StatusCode::NO_CONTENT),
        None => Err(Refusal::new(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("No schedule has the id {schedule_id}."),
        )),
    }
}

async fn publish_event(
    State(state): State<Shared>,
    headers: HeaderMap,
    body: Bytes,
) -> Answer<(StatusCode, Json<PublishedEvent>)> {
    let mut host = authorized(&state, &headers, Some("events.publish"))?;
    let event: EventPublication = parsed(&body, "a JSON object with a type and a data object")?;
    let owner = format!("{}.", host.approval.extension_id);
    if !event.r#type.starts_with(&owner) {
        return Err(Refusal::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "foreign_event_type",
            format!("Event types start with {owner} followed by a name."),
        ));
    }
    host.published.push(event);
    Ok((
        StatusCode::ACCEPTED,
        Json(PublishedEvent { id: Uuid::new_v4() }),
    ))
}

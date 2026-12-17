use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem};
use time::Date;
use time::format_description::well_known::Iso8601;
use uuid::Uuid;

use crate::domain::{AccessKey, KeyName};
use crate::error::GatewayError;
use crate::gateway::Gateway;
use crate::keys::{
    self, HeldKeys, KeyCard, KeyGuide, KeySettings, KeySettingsChange, KeyState, KeyUsage,
    KeyUsageReport, Lifetime,
};

const REQUEST_ID: &str = "x-request-id";

#[derive(Serialize)]
pub struct KeyList {
    keys: Vec<KeyCard>,
}

#[derive(Deserialize)]
pub struct NewKeyRequest {
    name: String,
    #[serde(default)]
    lifetime_days: Option<u32>,
    #[serde(default)]
    expires_on: Option<String>,
}

#[derive(Serialize)]
pub struct MintedKey {
    #[serde(flatten)]
    key: AccessKey,
    usage: KeyUsage,
    secret: String,
}

#[derive(Deserialize)]
pub struct RevokeRequest {
    reason: String,
}

#[derive(Deserialize, Default)]
pub struct HeldQuery {
    user: Option<Uuid>,
    state: Option<KeyState>,
}

#[derive(Deserialize, Default)]
pub struct RangeQuery {
    from: Option<String>,
    to: Option<String>,
}

fn request_id(headers: &HeaderMap) -> &str {
    headers
        .get(REQUEST_ID)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

fn date(value: Option<&str>, name: &str) -> Result<Option<Date>, GatewayError> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) => Date::parse(value, &Iso8601::DATE).map(Some).map_err(|_| {
            GatewayError::InvalidRequest(format!(
                "The {name} date {value:?} is not a date; use the form 2026-12-31."
            ))
        }),
    }
}

fn lifetime(request: &NewKeyRequest) -> Result<Lifetime, GatewayError> {
    match (
        request.lifetime_days,
        date(request.expires_on.as_deref(), "expiry")?,
    ) {
        (Some(_), Some(_)) => Err(GatewayError::InvalidKeyLifetime(
            "Give either a number of days or an expiry date, not both.".to_owned(),
        )),
        (Some(days), None) => Ok(Lifetime::Days(days)),
        (None, Some(date)) => Ok(Lifetime::Until(date)),
        (None, None) => Ok(Lifetime::Default),
    }
}

fn found(changed: bool, missing: &str) -> Result<StatusCode, Problem> {
    if changed {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(GatewayError::NotFound(missing.to_owned()).into())
    }
}

pub async fn mine(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<KeyList>, Problem> {
    Ok(Json(KeyList {
        keys: keys::mine(&state, caller.user()).await?,
    }))
}

pub async fn create(
    State(state): State<PluginState>,
    caller: Caller,
    headers: HeaderMap,
    Json(request): Json<NewKeyRequest>,
) -> Result<(StatusCode, Json<MintedKey>), Problem> {
    let name = KeyName::new(&request.name).map_err(GatewayError::from)?;
    let lifetime = lifetime(&request)?;
    let minted = keys::mint(&state, caller.user(), &name, lifetime, request_id(&headers)).await?;
    Ok((
        StatusCode::CREATED,
        Json(MintedKey {
            key: minted.key,
            usage: KeyUsage::default(),
            secret: minted.secret,
        }),
    ))
}

pub async fn revoke_mine(
    State(state): State<PluginState>,
    caller: Caller,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    let revoked = keys::revoke_own(&state, caller.user(), id, request_id(&headers)).await?;
    found(
        revoked,
        "You have no active access key with this id; it may already be revoked.",
    )
}

pub async fn guide(
    Extension(gateway): Extension<Arc<Gateway>>,
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<KeyGuide>, Problem> {
    Ok(Json(
        keys::guide(&state, caller.user(), gateway.address()).await?,
    ))
}

pub async fn settings(State(state): State<PluginState>) -> Result<Json<KeySettings>, Problem> {
    Ok(Json(keys::settings(&state).await?))
}

pub async fn save_settings(
    State(state): State<PluginState>,
    caller: Caller,
    headers: HeaderMap,
    Json(change): Json<KeySettingsChange>,
) -> Result<Json<KeySettings>, Problem> {
    Ok(Json(
        keys::save_settings(&state, caller.user(), change, request_id(&headers)).await?,
    ))
}

pub async fn everyone(
    State(state): State<PluginState>,
    Query(query): Query<HeldQuery>,
) -> Result<Json<HeldKeys>, Problem> {
    Ok(Json(keys::held(&state, query.user, query.state).await?))
}

pub async fn revoke_any(
    State(state): State<PluginState>,
    caller: Caller,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(request): Json<RevokeRequest>,
) -> Result<StatusCode, Problem> {
    let revoked = keys::revoke_any(
        &state,
        caller.user(),
        id,
        &request.reason,
        request_id(&headers),
    )
    .await?;
    found(
        revoked,
        "There is no active access key with this id; it may already be revoked or expired.",
    )
}

pub async fn usage(
    State(state): State<PluginState>,
    Query(query): Query<RangeQuery>,
) -> Result<Json<KeyUsageReport>, Problem> {
    let from = date(query.from.as_deref(), "start")?;
    let to = date(query.to.as_deref(), "end")?;
    Ok(Json(keys::usage(&state, from, to).await?))
}

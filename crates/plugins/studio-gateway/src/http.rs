use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, IdempotencyKey, PluginState, Problem, UserId};
use studio_ports::inference::ModelId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::{
    AccessKey, Caps, ChatUsage, ClassUsage, KeyLifetime, KeyName, LabCaps, LabId, LabToken,
    ModelContext, ModelOff, PersonalCaps, Priority, Settings, caps_warning,
};
use crate::error::GatewayError;
use crate::gateway::Gateway;
use crate::jobs::WarmUp;
use crate::scheduler::QueueSnapshot;
use crate::service;
use crate::store;

const USAGE_WINDOW: time::Duration = time::Duration::hours(24);

#[derive(Serialize)]
pub struct TokenList {
    tokens: Vec<LabToken>,
}

#[derive(Deserialize)]
pub struct TokenRequest {
    lab_id: String,
}

#[derive(Serialize)]
pub struct MintedToken {
    #[serde(flatten)]
    token: LabToken,
    secret: String,
}

#[derive(Serialize)]
pub struct AccessKeyList {
    keys: Vec<AccessKey>,
}

#[derive(Deserialize)]
pub struct AccessKeyRequest {
    name: String,
    lifetime_days: KeyLifetime,
}

#[derive(Serialize)]
pub struct MintedAccessKey {
    #[serde(flatten)]
    key: AccessKey,
    secret: String,
}

#[derive(Serialize)]
pub struct LabList {
    labs: Vec<LabCaps>,
}

#[derive(Deserialize)]
pub struct LabRequest {
    priority: Priority,
    caps: Caps,
}

#[derive(Serialize)]
pub struct PersonalCapsList {
    people: Vec<PersonalCaps>,
}

#[derive(Deserialize)]
pub struct PersonalCapsRequest {
    caps: Caps,
    reason: String,
}

#[derive(Serialize)]
pub struct ModelsOff {
    off: Vec<ModelOff>,
}

#[derive(Deserialize)]
pub struct ModelSwitchRequest {
    on: bool,
}

#[derive(Serialize)]
pub struct ModelSwitch {
    model: String,
    on: bool,
}

#[derive(Serialize)]
pub struct UsageReport {
    #[serde(with = "time::serde::rfc3339")]
    since: OffsetDateTime,
    classes: Vec<ClassUsage>,
    chat: ChatUsage,
}

#[derive(Serialize)]
pub struct PlaygroundLimits {
    caps: Caps,
    personal: bool,
}

pub async fn playground_limits(
    Extension(gateway): Extension<Arc<Gateway>>,
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<PlaygroundLimits>, Problem> {
    let settings = gateway.settings(state.db.pool()).await?;
    let personal = store::personal_caps(state.db.pool(), caller.user()).await?;
    Ok(Json(PlaygroundLimits {
        personal: personal.is_some(),
        caps: personal.unwrap_or(settings.playground_caps),
    }))
}

pub async fn tokens(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<TokenList>, Problem> {
    let tokens = store::active_tokens(state.db.pool(), caller.user(), state.clock.now()).await?;
    Ok(Json(TokenList { tokens }))
}

pub async fn mint_token(
    Extension(gateway): Extension<Arc<Gateway>>,
    State(state): State<PluginState>,
    caller: Caller,
    Json(request): Json<TokenRequest>,
) -> Result<(StatusCode, Json<MintedToken>), Problem> {
    let lab = LabId::new(request.lab_id).map_err(GatewayError::from)?;
    let minted = service::mint_token(&gateway, &state, &caller, lab).await?;
    Ok((
        StatusCode::CREATED,
        Json(MintedToken {
            token: minted.token,
            secret: minted.secret,
        }),
    ))
}

pub async fn revoke_token(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    let revoked =
        store::revoke_token(state.db.pool(), id, caller.user(), state.clock.now()).await?;
    found(
        revoked,
        "You have no active access key with this id; it may already be turned off.",
    )
}

#[derive(Serialize)]
pub struct AccessKeyHolders {
    users: Vec<Uuid>,
}

pub async fn access_key_holders(
    State(state): State<PluginState>,
) -> Result<Json<AccessKeyHolders>, Problem> {
    let users = store::access_key_holders(state.db.pool(), state.clock.now()).await?;
    Ok(Json(AccessKeyHolders { users }))
}

pub async fn access_keys(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<AccessKeyList>, Problem> {
    let keys = store::active_access_keys(state.db.pool(), caller.user(), state.clock.now()).await?;
    Ok(Json(AccessKeyList { keys }))
}

pub async fn mint_access_key(
    State(state): State<PluginState>,
    caller: Caller,
    Json(request): Json<AccessKeyRequest>,
) -> Result<(StatusCode, Json<MintedAccessKey>), Problem> {
    let name = KeyName::new(&request.name).map_err(GatewayError::from)?;
    let minted =
        service::mint_access_key(&state, caller.user(), &name, request.lifetime_days).await?;
    Ok((
        StatusCode::CREATED,
        Json(MintedAccessKey {
            key: minted.key,
            secret: minted.secret,
        }),
    ))
}

pub async fn revoke_access_key(
    State(state): State<PluginState>,
    caller: Caller,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    let revoked =
        store::revoke_access_key(state.db.pool(), id, caller.user(), state.clock.now()).await?;
    found(
        revoked,
        "You have no active access key with this id; it may already be revoked.",
    )
}

#[derive(Serialize)]
pub struct SettingsView {
    #[serde(flatten)]
    settings: Settings,
    model_context: Option<ModelContext>,
    lab_caps_warning: Option<String>,
    playground_caps_warning: Option<String>,
}

async fn view(
    gateway: &Gateway,
    state: &PluginState,
    settings: Settings,
) -> Result<Json<SettingsView>, Problem> {
    let model_context = service::smallest_context(gateway, state.db.pool()).await?;
    let warning = |name: &str, caps: Caps| {
        model_context
            .as_ref()
            .and_then(|context| caps_warning(name, caps, context))
    };
    Ok(Json(SettingsView {
        lab_caps_warning: warning("lab", settings.lab_caps),
        playground_caps_warning: warning("playground", settings.playground_caps),
        settings,
        model_context,
    }))
}

pub async fn settings(
    Extension(gateway): Extension<Arc<Gateway>>,
    State(state): State<PluginState>,
) -> Result<Json<SettingsView>, Problem> {
    let settings = gateway.settings(state.db.pool()).await?;
    view(&gateway, &state, settings).await
}

pub async fn save_settings(
    Extension(gateway): Extension<Arc<Gateway>>,
    State(state): State<PluginState>,
    Json(settings): Json<Settings>,
) -> Result<Json<SettingsView>, Problem> {
    let saved = service::save_settings(&gateway, &state, settings).await?;
    view(&gateway, &state, saved).await
}

pub async fn labs(State(state): State<PluginState>) -> Result<Json<LabList>, Problem> {
    Ok(Json(LabList {
        labs: store::labs(state.db.pool()).await?,
    }))
}

pub async fn save_lab(
    State(state): State<PluginState>,
    Path(lab): Path<String>,
    Json(request): Json<LabRequest>,
) -> Result<Json<LabCaps>, Problem> {
    if request.priority == Priority::Playground {
        return Err(GatewayError::InvalidRequest(
            "A lab runs as live class, graded work or tutor; the playground class is only for the playground page.".to_owned(),
        )
        .into());
    }
    let lab = LabCaps {
        lab_id: LabId::new(lab).map_err(GatewayError::from)?,
        priority: request.priority,
        caps: request.caps.check("Lab caps").map_err(GatewayError::from)?,
    };
    store::save_lab(state.db.pool(), &lab, state.clock.now()).await?;
    Ok(Json(lab))
}

pub async fn delete_lab(
    State(state): State<PluginState>,
    Path(lab): Path<String>,
) -> Result<StatusCode, Problem> {
    let lab = LabId::new(lab).map_err(GatewayError::from)?;
    let deleted = store::delete_lab(state.db.pool(), &lab).await?;
    found(
        deleted,
        format!("Lab {lab} has no caps of its own; it already uses the defaults."),
    )
}

pub async fn people(State(state): State<PluginState>) -> Result<Json<PersonalCapsList>, Problem> {
    Ok(Json(PersonalCapsList {
        people: store::personal_caps_list(state.db.pool()).await?,
    }))
}

pub async fn save_person(
    State(state): State<PluginState>,
    Path(user): Path<Uuid>,
    Json(request): Json<PersonalCapsRequest>,
) -> Result<Json<PersonalCaps>, Problem> {
    let reason = request.reason.trim();
    if reason.is_empty() {
        return Err(GatewayError::InvalidRequest(
            "Say why this person needs their own caps, for example an exam adjustment.".to_owned(),
        )
        .into());
    }
    let personal = PersonalCaps {
        user_id: UserId::from_uuid(user),
        caps: request
            .caps
            .check("Personal caps")
            .map_err(GatewayError::from)?,
        reason: reason.to_owned(),
    };
    store::save_personal_caps(state.db.pool(), &personal, state.clock.now()).await?;
    Ok(Json(personal))
}

pub async fn delete_person(
    State(state): State<PluginState>,
    Path(user): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    let deleted = store::delete_personal_caps(state.db.pool(), UserId::from_uuid(user)).await?;
    found(
        deleted,
        "This person has no caps of their own; they already use the lab's caps.",
    )
}

pub async fn models_off(State(state): State<PluginState>) -> Result<Json<ModelsOff>, Problem> {
    Ok(Json(ModelsOff {
        off: store::models_off(state.db.pool()).await?,
    }))
}

pub async fn switch_model(
    State(state): State<PluginState>,
    caller: Caller,
    Path(model): Path<String>,
    Json(request): Json<ModelSwitchRequest>,
) -> Result<Json<ModelSwitch>, Problem> {
    let model =
        ModelId::new(model).map_err(|error| GatewayError::InvalidRequest(format!("{error}.")))?;
    service::set_model_on(&state, &caller, &model, request.on).await?;
    Ok(Json(ModelSwitch {
        model: model.as_str().to_owned(),
        on: request.on,
    }))
}

pub async fn queue(
    Extension(gateway): Extension<Arc<Gateway>>,
    State(state): State<PluginState>,
) -> Result<Json<QueueSnapshot>, Problem> {
    gateway.settings(state.db.pool()).await?;
    Ok(Json(gateway.scheduler.snapshot()))
}

pub async fn usage(State(state): State<PluginState>) -> Result<Json<UsageReport>, Problem> {
    let since = state.clock.now().saturating_sub(USAGE_WINDOW);
    let classes = store::usage_since(state.db.pool(), since).await?;
    let chat = store::chat_usage_since(state.db.pool(), since).await?;
    Ok(Json(UsageReport {
        since,
        classes,
        chat,
    }))
}

pub async fn warm_up(State(state): State<PluginState>) -> Result<StatusCode, Problem> {
    let unavailable = |error: &dyn std::fmt::Display| {
        tracing::error!(%error, "the warm-up job could not be queued");
        Problem::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "warm_up_unavailable",
            "The warm-up could not be queued. Try again in a minute; if it keeps failing, check the server log.",
        )
    };
    let minute = state.clock.now().unix_timestamp().div_euclid(60);
    let key =
        IdempotencyKey::new(format!("warm-up-{minute}")).map_err(|error| unavailable(&error))?;
    state
        .jobs
        .enqueue(&WarmUp, &key)
        .await
        .map_err(|error| unavailable(&error))?;
    Ok(StatusCode::ACCEPTED)
}

fn found(changed: bool, missing: impl Into<String>) -> Result<StatusCode, Problem> {
    if changed {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(GatewayError::NotFound(missing.into()).into())
    }
}

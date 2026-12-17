use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use studio_plugin::{Caller, Permission, PluginState, Scope, UserId};
use studio_ports::inference::{
    Embedding, EmbeddingRequest, InferenceBackend, InferenceError, ModelId, ModelKind, Tier,
    ToolChatMessage, ToolStreamEvent, ToolTokenStream,
};
use studio_ports::labs::LabStanding;
use studio_ports::roster::PersonId;
use time::OffsetDateTime;
use tokio::time::Instant;
use uuid::Uuid;

use crate::budget;
use crate::domain::{
    Grant, LabId, LabToken, ModelContext, Outcome, Priority, PromptRefused, RequestKind, Settings,
    Source, conversation_tokens, embedding_input_tokens, fit_window_beside,
    granted_completion_tokens,
};
use crate::error::GatewayError;
use crate::gateway::Gateway;
use crate::keys::{self, gate::KeyStanding};
use crate::live;
use crate::metering::{Draft, MeteredStream, Trace};
use crate::store::{self, NewLabToken};
use crate::tiers;
use crate::tools::{self, Ask, ToolUse};

const UPSTREAM_START_LIMIT: Duration = Duration::from_secs(30);
const TOKEN_PREFIX: &str = "studio-lab-";
pub(crate) const KEY_PREFIX: &str = "studio-key-";
const TOKEN_LIFETIME: time::Duration = time::Duration::hours(12);
const TEACH_LAB: Permission = Permission::new("labs.publish");

pub struct Question {
    pub model: ModelId,
    pub messages: Vec<ToolChatMessage>,
    pub requested: Option<NonZeroU32>,
    pub tools: ToolUse,
}

pub struct Answer {
    pub id: Uuid,
    pub model: ModelId,
    pub created: OffsetDateTime,
    pub granted: NonZeroU32,
    pub tokens: MeteredStream<ToolStreamEvent>,
}

pub struct EmbeddingAsk {
    pub model: ModelId,
    pub inputs: Vec<String>,
}

pub struct Embedded {
    pub model: ModelId,
    pub vectors: Vec<Embedding>,
    pub prompt_tokens: u32,
    pub queue_wait: Duration,
}

pub struct MintedToken {
    pub token: LabToken,
    pub secret: String,
}

pub async fn answer(
    gateway: &Gateway,
    state: &PluginState,
    caller: &Caller,
    credentials: Credentials<'_>,
    question: Question,
) -> Result<Answer, GatewayError> {
    let lab_token = credentials.lab_token;
    let arrived = Instant::now();
    let created = state.clock.now();
    let pool = state.db.pool();
    let private = chat_engine(gateway, pool, caller, lab_token.is_some(), &question.model).await?;
    let settings = gateway.settings(pool).await?;
    let mut grant = grant(pool, settings, caller.user(), lab_token, created).await?;
    let uses_tools = tools::uses_tools(&question.messages, &question.tools);
    if uses_tools && grant.lab.is_some() {
        return Err(GatewayError::ToolsNotAllowedInLab);
    }
    let access_key = access_key_id(pool, credentials.access_key).await?;
    let key = key_standing(gateway, state, caller, access_key, created).await?;
    if let Some(key) = &key {
        grant.priority = key.priority();
    }
    if let Some(lab) = &grant.lab {
        let standing = ensure_lab_open(gateway, caller, lab, created).await?;
        if !grant.personal
            && let Some(tokens) = live::class_answer_tokens(pool, standing.class_session).await?
        {
            grant.caps.completion_tokens = tokens;
        }
    }
    let tiers = tiers::reachable(caller, lab_token.is_some());
    let context = model_context(gateway, private.as_deref(), tiers, &question.model).await;
    let tool_tokens = question.tools.estimated();
    let (messages, granted) = fit_window_beside(
        question.messages,
        tool_tokens,
        grant.caps.prompt_tokens,
        context,
        granted_completion_tokens(question.requested, grant.caps.completion_tokens),
    )
    .map_err(|refused| over_the_cap(refused, tool_tokens))?;
    let id = Uuid::now_v7();
    let prompt_estimate = conversation_tokens(&messages).saturating_add(tool_tokens);
    let source = chat_source(grant.lab.is_some(), credentials.access_key.is_some());
    let mut draft = Draft {
        state: state.clone(),
        id,
        user: caller.user(),
        lab: grant.lab,
        priority: Some(grant.priority),
        model: question.model.as_str().to_owned(),
        kind: RequestKind::Chat,
        source,
        tier: None,
        access_key,
        hold: None,
        requested: question.requested,
        granted: Some(granted),
        prompt_estimate,
        arrived,
        at: created,
        trace: Trace::new(&gateway.traces, || {
            tools::prompt(&messages, &question.tools)
        }),
    };
    let granted = match &key {
        Some(key) => match keys::gate::spend(gateway, key, prompt_estimate, granted, created) {
            Ok(granted) => {
                draft.granted = Some(granted);
                granted
            }
            Err(refusal) => {
                return Err(draft.ended(Outcome::Refused, arrived.elapsed(), refusal));
            }
        },
        None => granted,
    };
    let granted =
        match budget::reserve(state, caller.user(), created, prompt_estimate, granted).await {
            Ok(budgeted) => {
                draft.hold = budgeted.hold;
                draft.granted = Some(budgeted.output);
                budgeted.output
            }
            Err(refusal) => {
                return Err(draft.ended(Outcome::Refused, arrived.elapsed(), refusal));
            }
        };
    let admission = match gateway.scheduler.admit(caller.user(), grant.priority).await {
        Ok(admission) => admission,
        Err(refusal) => {
            return Err(draft.ended(
                Outcome::Refused,
                arrived.elapsed(),
                GatewayError::from(refusal),
            ));
        }
    };
    let ask = Ask::new(
        question.model.clone(),
        messages,
        granted,
        question.tools,
        uses_tools,
    );
    let tokens = match begin(gateway, private, tiers, ask, &mut draft).await {
        Ok(tokens) => tokens,
        Err(error) => {
            return Err(draft.ended(Outcome::Failed, admission.waited, error));
        }
    };
    Ok(Answer {
        id,
        model: question.model,
        created,
        granted,
        tokens: MeteredStream::new(tokens, Some(admission.permit), draft, admission.waited),
    })
}

async fn begin(
    gateway: &Gateway,
    private: Option<Arc<dyn InferenceBackend>>,
    tiers: &[Tier],
    ask: Ask,
    draft: &mut Draft,
) -> Result<ToolTokenStream, GatewayError> {
    let started = tokio::time::timeout(UPSTREAM_START_LIMIT, async {
        if let Some(engine) = private {
            return ask.send(&*engine, Tier::Researcher).await;
        }
        let tier = tiers::serving(&*gateway.inference, tiers, ask.model()).await?;
        draft.tier = Some(tier);
        ask.send(&*gateway.inference, tier).await
    })
    .await;
    started
        .map_err(|_| GatewayError::UpstreamTimeout(UPSTREAM_START_LIMIT))
        .and_then(|started| started)
}

fn over_the_cap(refused: PromptRefused, tool_tokens: u32) -> GatewayError {
    match refused {
        PromptRefused::OverCap(over) if tool_tokens > 0 => GatewayError::PromptOverCapWithTools {
            estimated: over.estimated,
            cap: over.cap,
            tools: tool_tokens,
        },
        other => other.into(),
    }
}

async fn model_context(
    gateway: &Gateway,
    private: Option<&dyn InferenceBackend>,
    tiers: &[Tier],
    model: &ModelId,
) -> Option<NonZeroU32> {
    let Some(engine) = private else {
        return gateway.context_of(tiers, model).await;
    };
    engine
        .models(Tier::Researcher)
        .await
        .ok()?
        .into_iter()
        .find(|info| info.id == *model)?
        .context_tokens
}

fn chat_source(lab: bool, access_key: bool) -> Source {
    if lab {
        Source::Lab
    } else if access_key {
        Source::ApiKey
    } else {
        Source::Playground
    }
}

async fn chat_engine(
    gateway: &Gateway,
    pool: &PgPool,
    caller: &Caller,
    lab: bool,
    model: &ModelId,
) -> Result<Option<Arc<dyn InferenceBackend>>, GatewayError> {
    let private = if lab {
        None
    } else {
        gateway.private.engine(caller.user(), model).await?
    };
    if private.is_none() {
        ensure_model_on(pool, model).await?;
        ensure_not_withheld(gateway, model).await?;
    }
    Ok(private)
}

pub async fn embed(
    gateway: &Gateway,
    state: &PluginState,
    caller: &Caller,
    credentials: Credentials<'_>,
    ask: EmbeddingAsk,
) -> Result<Embedded, GatewayError> {
    let lab_token = credentials.lab_token;
    let arrived = Instant::now();
    let created = state.clock.now();
    let pool = state.db.pool();
    let estimate = embedding_input_tokens(&ask.inputs)?;
    ensure_model_on(pool, &ask.model).await?;
    ensure_not_withheld(gateway, &ask.model).await?;
    let settings = gateway.settings(pool).await?;
    let mut grant = grant(pool, settings, caller.user(), lab_token, created).await?;
    if let Some(lab) = &grant.lab {
        ensure_lab_open(gateway, caller, lab, created).await?;
    }
    let access_key = access_key_id(pool, credentials.access_key).await?;
    let key = key_standing(gateway, state, caller, access_key, created).await?;
    if let Some(key) = &key {
        grant.priority = key.priority();
    }
    let mut draft = Draft {
        state: state.clone(),
        id: Uuid::now_v7(),
        user: caller.user(),
        lab: grant.lab,
        priority: Some(grant.priority),
        model: ask.model.as_str().to_owned(),
        kind: RequestKind::Embedding,
        source: Source::Embeddings,
        tier: None,
        access_key,
        hold: None,
        requested: None,
        granted: None,
        prompt_estimate: estimate,
        arrived,
        at: created,
        trace: Trace::new(&gateway.traces, || {
            serde_json::to_string(&ask.inputs).unwrap_or_default()
        }),
    };
    if let Some(key) = &key
        && let Err(refusal) = keys::gate::spend(gateway, key, estimate, NonZeroU32::MIN, created)
    {
        return Err(draft.ended(Outcome::Refused, arrived.elapsed(), refusal));
    }
    match budget::reserve(state, caller.user(), created, estimate, NonZeroU32::MIN).await {
        Ok(budgeted) => draft.hold = budgeted.hold,
        Err(refusal) => {
            return Err(draft.ended(Outcome::Refused, arrived.elapsed(), refusal));
        }
    }
    let admission = match gateway.scheduler.admit(caller.user(), grant.priority).await {
        Ok(admission) => admission,
        Err(refusal) => {
            return Err(draft.ended(
                Outcome::Refused,
                arrived.elapsed(),
                GatewayError::from(refusal),
            ));
        }
    };
    let tiers = tiers::reachable(caller, lab_token.is_some());
    let request = EmbeddingRequest {
        model: ask.model.clone(),
        inputs: ask.inputs,
    };
    let answered = tokio::time::timeout(UPSTREAM_START_LIMIT, async {
        let tier = tiers::embedding_tier(&*gateway.inference, tiers, &request.model).await?;
        draft.tier = Some(tier);
        Ok::<_, GatewayError>(gateway.inference.embed(tier, request).await?)
    })
    .await;
    let queue_wait = admission.waited;
    drop(admission.permit);
    let embeddings = match answered {
        Ok(Ok(embeddings)) => embeddings,
        Ok(Err(error)) => {
            return Err(draft.ended(Outcome::Failed, queue_wait, error));
        }
        Err(_) => {
            let error = GatewayError::UpstreamTimeout(UPSTREAM_START_LIMIT);
            return Err(draft.ended(Outcome::Failed, queue_wait, error));
        }
    };
    let prompt_tokens = embeddings.prompt_tokens.unwrap_or(estimate);
    draft.answered(prompt_tokens, queue_wait);
    Ok(Embedded {
        model: ask.model,
        vectors: embeddings.vectors,
        prompt_tokens,
        queue_wait,
    })
}

async fn key_standing(
    gateway: &Gateway,
    state: &PluginState,
    caller: &Caller,
    access_key: Option<Uuid>,
    now: OffsetDateTime,
) -> Result<Option<KeyStanding>, GatewayError> {
    match access_key {
        Some(key) => Ok(Some(
            keys::gate::standing(gateway, state, caller.user(), key, now).await?,
        )),
        None => Ok(None),
    }
}

#[derive(Clone, Copy, Default)]
pub struct Credentials<'a> {
    pub lab_token: Option<&'a str>,
    pub access_key: Option<&'a str>,
}

async fn access_key_id(pool: &PgPool, secret: Option<&str>) -> Result<Option<Uuid>, GatewayError> {
    match secret {
        Some(secret) if secret.starts_with(KEY_PREFIX) => {
            store::access_key_id(pool, &digest(secret)).await
        }
        _ => Ok(None),
    }
}

pub fn access_key_of(authorization: &str) -> Option<&str> {
    authorization
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|key| key.starts_with(KEY_PREFIX))
}

async fn ensure_model_on(pool: &PgPool, model: &ModelId) -> Result<(), GatewayError> {
    let off = store::models_off(pool).await?;
    if off.iter().any(|entry| entry.model == model.as_str()) {
        Err(GatewayError::ModelOff(model.clone()))
    } else {
        Ok(())
    }
}

async fn ensure_not_withheld(gateway: &Gateway, model: &ModelId) -> Result<(), GatewayError> {
    if gateway.private.withheld(model).await? {
        Err(InferenceError::ModelNotFound(model.clone()).into())
    } else {
        Ok(())
    }
}

pub async fn set_model_on(
    state: &PluginState,
    caller: &Caller,
    model: &ModelId,
    on: bool,
) -> Result<(), GatewayError> {
    let pool = state.db.pool();
    if on {
        store::turn_model_on(pool, model.as_str()).await
    } else {
        store::turn_model_off(pool, model.as_str(), caller.user(), state.clock.now()).await
    }
}

async fn grant(
    pool: &PgPool,
    settings: Settings,
    user: UserId,
    lab_token: Option<&str>,
    now: OffsetDateTime,
) -> Result<Grant, GatewayError> {
    let Some(secret) = lab_token else {
        let personal = store::personal_caps(pool, user).await?;
        return Ok(Grant {
            lab: None,
            priority: Priority::Playground,
            personal: personal.is_some(),
            caps: personal.unwrap_or(settings.playground_caps),
        });
    };
    if studio_auth::service::is_turned_off(pool, user.as_uuid())
        .await
        .map_err(|error| GatewayError::InvalidRequest(error.to_string()))?
    {
        return Err(GatewayError::InvalidLabToken);
    }
    let found = store::token_grant(pool, &digest(secret), user, now)
        .await?
        .ok_or(GatewayError::InvalidLabToken)?;
    let (priority, lab_caps) = found
        .lab_caps
        .unwrap_or((Priority::GradedWork, settings.lab_caps));
    Ok(Grant {
        lab: Some(found.lab),
        priority,
        personal: found.personal.is_some(),
        caps: found.personal.unwrap_or(lab_caps),
    })
}

async fn ensure_lab_open(
    gateway: &Gateway,
    caller: &Caller,
    lab: &LabId,
    now: OffsetDateTime,
) -> Result<LabStanding, GatewayError> {
    let person = PersonId::from_uuid(caller.user().as_uuid());
    let standing = gateway.labs.standing(lab.as_str(), person, now).await?;
    let teaches = standing
        .labs
        .iter()
        .any(|&id| caller.holds_on(TEACH_LAB, Scope::Lab(id)));
    if standing.open_to_person || teaches {
        Ok(standing)
    } else {
        Err(GatewayError::LabNotOpen)
    }
}

pub async fn mint_token(
    gateway: &Gateway,
    state: &PluginState,
    caller: &Caller,
    lab: LabId,
) -> Result<MintedToken, GatewayError> {
    ensure_lab_open(gateway, caller, &lab, state.clock.now()).await?;
    let user = caller.user();
    let mut random = [0_u8; 32];
    getrandom::fill(&mut random)?;
    let secret = format!("{TOKEN_PREFIX}{}", URL_SAFE_NO_PAD.encode(random));
    let at = state.clock.now();
    let token = LabToken {
        id: Uuid::now_v7(),
        lab_id: lab,
        expires_at: at.saturating_add(TOKEN_LIFETIME),
    };
    store::insert_token(
        state.db.pool(),
        &NewLabToken {
            id: token.id,
            hash: &digest(&secret),
            user,
            lab: &token.lab_id,
            expires_at: token.expires_at,
            at,
        },
    )
    .await?;
    Ok(MintedToken { token, secret })
}

pub async fn access_key_owner(
    pool: &PgPool,
    secret: &str,
    now: OffsetDateTime,
) -> Result<Option<UserId>, GatewayError> {
    if !secret.starts_with(KEY_PREFIX) {
        return Ok(None);
    }
    store::use_access_key(pool, &digest(secret), now).await
}

pub async fn revoke_lab_tokens(
    state: &PluginState,
    user: UserId,
    lab: &str,
) -> Result<(), GatewayError> {
    let at = state.clock.now();
    let mut transaction = state.db.pool().begin().await?;
    for token in store::active_tokens(&mut *transaction, user, at).await? {
        if token.lab_id.as_str() == lab {
            store::revoke_token(&mut *transaction, token.id, user, at).await?;
        }
    }
    transaction.commit().await?;
    Ok(())
}

pub async fn revoke_everything(state: &PluginState, user: UserId) -> Result<u64, GatewayError> {
    let at = state.clock.now();
    let mut transaction = state.db.pool().begin().await?;
    let revoked = store::revoke_all_of(&mut transaction, user, at).await?;
    transaction.commit().await?;
    Ok(revoked)
}

pub async fn save_settings(
    gateway: &Gateway,
    state: &PluginState,
    settings: Settings,
) -> Result<Settings, GatewayError> {
    let settings = settings.check()?;
    let pool = state.db.pool();
    gateway.settings(pool).await?;
    store::save_settings(pool, &settings, state.clock.now()).await?;
    gateway.apply(settings);
    Ok(settings)
}

pub async fn smallest_context(
    gateway: &Gateway,
    pool: &PgPool,
) -> Result<Option<ModelContext>, GatewayError> {
    let off = store::models_off(pool).await?;
    let Ok(offered) = tiers::offered(
        &*gateway.inference,
        &[Tier::Student, Tier::Researcher],
        &off,
    )
    .await
    else {
        return Ok(None);
    };
    Ok(offered
        .into_iter()
        .filter(|(_, model)| model.kind == ModelKind::Chat)
        .filter_map(|(_, model)| {
            model.context_tokens.map(|tokens| ModelContext {
                model: model.id.as_str().to_owned(),
                tokens,
            })
        })
        .min_by_key(|context| context.tokens))
}

pub fn lab_token_of(authorization: &str) -> Option<&str> {
    authorization
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|token| !token.is_empty() && !token.starts_with(KEY_PREFIX))
}

pub(crate) fn digest(secret: &str) -> [u8; 32] {
    Sha256::digest(secret.as_bytes()).into()
}

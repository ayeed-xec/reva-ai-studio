pub(crate) mod gate;
pub(crate) mod store;

use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection};
use studio_db::audit::{AuditId, NewAuditEvent};
use studio_plugin::{PluginState, UserId, day_text, studio_date};
use time::{Date, OffsetDateTime, PrimitiveDateTime, Time};
use uuid::Uuid;

use crate::budget::{self, IST, Period, ist_day};
use crate::domain::{AccessKey, InvalidSettings, KeyName};
use crate::error::GatewayError;
use crate::service::{KEY_PREFIX, digest};
use crate::store::NewAccessKey;

pub const LIFETIME_DAYS: (u32, u32) = (1, 365);
pub const KEYS_PER_PERSON: (u32, u32) = (1, 50);
pub const REQUESTS_PER_MINUTE: (u32, u32) = (1, 6000);
pub const DAILY_TOKENS: (i64, i64) = (1_000, 1_000_000_000);
pub const MAX_REASON_LENGTH: usize = 300;
const AUDIT_METHOD: &str = "ACCESS_KEY";
const AUDIT_AREA: &str = "gateway";
const KEYS_PATH: &str = "/api/gateway/access-keys";
const LISTED_AT_MOST: usize = 500;
const USAGE_ROWS_AT_MOST: usize = 200;
const DEFAULT_USAGE_DAYS: i64 = 29;
const MAX_USAGE_DAYS: i64 = 731;
const DISABLED_REASON: &str = "The account was disabled.";
const SWEEP_REQUEST: &str = "access key expiry";
const DISABLED_REQUEST: &str = "account disabled";
const MAX_AUDIT_DETAIL: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyRules {
    pub default_lifetime_days: u32,
    pub max_lifetime_days: u32,
    pub keys_per_person: u32,
    pub requests_per_minute: u32,
    pub lab_priority: bool,
    pub pause_in_restricted_labs: bool,
}

fn within(label: &str, unit: &str, value: i64, range: (i64, i64)) -> Result<(), InvalidSettings> {
    if (range.0..=range.1).contains(&value) {
        Ok(())
    } else {
        Err(InvalidSettings(format!(
            "{label}: enter a whole number from {} to {} {unit}; {} was entered.",
            budget::grouped(range.0),
            budget::grouped(range.1),
            budget::grouped(value),
        )))
    }
}

fn wide(range: (u32, u32)) -> (i64, i64) {
    (i64::from(range.0), i64::from(range.1))
}

impl KeyRules {
    pub fn check(self) -> Result<Self, InvalidSettings> {
        within(
            "Default key lifetime",
            "days",
            i64::from(self.default_lifetime_days),
            wide(LIFETIME_DAYS),
        )?;
        within(
            "Longest key lifetime",
            "days",
            i64::from(self.max_lifetime_days),
            wide(LIFETIME_DAYS),
        )?;
        if self.default_lifetime_days > self.max_lifetime_days {
            return Err(InvalidSettings(format!(
                "The default key lifetime is {} days, longer than the longest lifetime of {} days. Lower the default or raise the longest lifetime.",
                self.default_lifetime_days, self.max_lifetime_days
            )));
        }
        within(
            "Keys per person",
            "keys",
            i64::from(self.keys_per_person),
            wide(KEYS_PER_PERSON),
        )?;
        within(
            "Requests per minute for each key",
            "requests",
            i64::from(self.requests_per_minute),
            wide(REQUESTS_PER_MINUTE),
        )?;
        Ok(self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, FromRow)]
pub struct RoleBudget {
    pub role: String,
    pub name: String,
    pub daily_tokens: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RoleBudgetChange {
    pub role: String,
    pub daily_tokens: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Range {
    pub min: i64,
    pub max: i64,
}

impl From<(i64, i64)> for Range {
    fn from(range: (i64, i64)) -> Self {
        Self {
            min: range.0,
            max: range.1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Ranges {
    pub lifetime_days: Range,
    pub keys_per_person: Range,
    pub requests_per_minute: Range,
    pub daily_tokens: Range,
}

impl Ranges {
    fn allowed() -> Self {
        Self {
            lifetime_days: wide(LIFETIME_DAYS).into(),
            keys_per_person: wide(KEYS_PER_PERSON).into(),
            requests_per_minute: wide(REQUESTS_PER_MINUTE).into(),
            daily_tokens: DAILY_TOKENS.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeySettings {
    #[serde(flatten)]
    pub rules: KeyRules,
    pub role_budgets: Vec<RoleBudget>,
    pub ranges: Ranges,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct KeySettingsChange {
    #[serde(flatten)]
    pub rules: KeyRules,
    #[serde(default)]
    pub role_budgets: Vec<RoleBudgetChange>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct KeyUsage {
    pub requests: i64,
    pub refused: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

impl KeyUsage {
    fn plus(self, other: Self) -> Self {
        Self {
            requests: self.requests.saturating_add(other.requests),
            refused: self.refused.saturating_add(other.refused),
            input_tokens: self.input_tokens.saturating_add(other.input_tokens),
            output_tokens: self.output_tokens.saturating_add(other.output_tokens),
        }
    }

    fn tokens(self) -> i64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeyCard {
    #[serde(flatten)]
    pub key: AccessKey,
    pub usage: KeyUsage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyState {
    Active,
    Expired,
    Revoked,
}

impl KeyState {
    pub fn key(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Expired => "expired",
            Self::Revoked => "revoked",
        }
    }

    fn of(
        revoked_at: Option<OffsetDateTime>,
        expires_at: OffsetDateTime,
        now: OffsetDateTime,
    ) -> Self {
        if revoked_at.is_some() {
            Self::Revoked
        } else if expires_at <= now {
            Self::Expired
        } else {
            Self::Active
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Owner {
    pub user_id: Uuid,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub role: Option<String>,
    pub role_name: Option<String>,
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HeldKey {
    pub id: Uuid,
    pub name: String,
    pub owner: Owner,
    pub state: KeyState,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_used_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub revoked_at: Option<OffsetDateTime>,
    pub revoked_by: Option<String>,
    pub revoke_reason: Option<String>,
    pub usage: KeyUsage,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HeldKeys {
    pub keys: Vec<HeldKey>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeyUsageLine {
    pub id: Uuid,
    pub name: String,
    pub user_id: Uuid,
    pub owner: Option<String>,
    pub role: Option<String>,
    #[serde(flatten)]
    pub usage: KeyUsage,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PersonUsageLine {
    pub user_id: Uuid,
    pub name: Option<String>,
    pub role: Option<String>,
    pub keys: i64,
    #[serde(flatten)]
    pub usage: KeyUsage,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeyUsageReport {
    pub from: String,
    pub to: String,
    pub totals: KeyUsage,
    pub by_key: Vec<KeyUsageLine>,
    pub by_person: Vec<PersonUsageLine>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeyGuide {
    pub base_url: Option<String>,
    pub keys_per_person: u32,
    pub default_lifetime_days: u32,
    pub max_lifetime_days: u32,
    pub requests_per_minute: u32,
    pub role: Option<String>,
    pub daily_tokens: Option<i64>,
    pub used_today: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub resets_at: OffsetDateTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifetime {
    Default,
    Days(u32),
    Until(Date),
}

pub struct Minted {
    pub key: AccessKey,
    pub secret: String,
}

pub fn expiry(
    rules: &KeyRules,
    now: OffsetDateTime,
    lifetime: Lifetime,
) -> Result<OffsetDateTime, GatewayError> {
    let days = |count: u32| time::Duration::days(i64::from(count));
    let longest = now.saturating_add(days(rules.max_lifetime_days));
    match lifetime {
        Lifetime::Default => Ok(now.saturating_add(days(rules.default_lifetime_days))),
        Lifetime::Days(count) if (1..=rules.max_lifetime_days).contains(&count) => {
            Ok(now.saturating_add(days(count)))
        }
        Lifetime::Days(count) => Err(GatewayError::InvalidKeyLifetime(format!(
            "An access key lasts from 1 to {} days; {count} days was asked for.",
            rules.max_lifetime_days
        ))),
        Lifetime::Until(date) => {
            let today = ist_day(now);
            let last = ist_day(longest);
            if date < today {
                return Err(GatewayError::InvalidKeyLifetime(format!(
                    "The expiry date {} is in the past. Choose {} or a later date.",
                    day_text(date),
                    day_text(today)
                )));
            }
            if date > last {
                return Err(GatewayError::InvalidKeyLifetime(format!(
                    "An access key lasts at most {} days, so the latest expiry date is {}; {} was asked for.",
                    rules.max_lifetime_days,
                    day_text(last),
                    day_text(date)
                )));
            }
            let end = date.next_day().map_or(longest, |next| {
                PrimitiveDateTime::new(next, Time::MIDNIGHT).assume_offset(IST)
            });
            Ok(end.min(longest))
        }
    }
}

struct Note<'a> {
    actor: Option<UserId>,
    target: Uuid,
    key: Option<Uuid>,
    request_id: &'a str,
    detail: String,
    at: OffsetDateTime,
}

async fn audit(connection: &mut PgConnection, note: Note<'_>) -> Result<(), GatewayError> {
    let id = AuditId::generate();
    let path = note
        .key
        .map_or_else(|| KEYS_PATH.to_owned(), |key| format!("{KEYS_PATH}/{key}"));
    studio_db::store::begin_audit(
        &mut *connection,
        &NewAuditEvent {
            id,
            request_id: note.request_id,
            actor: note.actor.map(UserId::as_uuid),
            method: AUDIT_METHOD,
            path: &path,
            plugin: Some(AUDIT_AREA),
            at: note.at,
        },
    )
    .await?;
    let detail: String = note.detail.chars().take(MAX_AUDIT_DETAIL).collect();
    studio_db::store::describe_audit(&mut *connection, id, Some(note.target), &detail).await?;
    studio_db::store::finish_audit(&mut *connection, id, 200, note.at).await?;
    Ok(())
}

pub async fn note_expired(state: &PluginState) {
    if let Err(error) = sweep_expired(state).await {
        tracing::warn!(%error, "expired access keys could not be written to the audit log");
    }
}

async fn sweep_expired(state: &PluginState) -> Result<(), GatewayError> {
    let now = state.clock.now();
    let mut transaction = state.db.pool().begin().await?;
    for ended in store::note_expired(&mut transaction, now).await? {
        audit(
            &mut transaction,
            Note {
                actor: None,
                target: ended.user_id,
                key: Some(ended.id),
                request_id: SWEEP_REQUEST,
                detail: format!("Access key \"{}\" expired", ended.name),
                at: ended.expires_at,
            },
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(())
}

pub async fn mint(
    state: &PluginState,
    user: UserId,
    name: &KeyName,
    lifetime: Lifetime,
    request_id: &str,
) -> Result<Minted, GatewayError> {
    note_expired(state).await;
    let at = state.clock.now();
    let mut transaction = state.db.pool().begin().await?;
    let rules = store::rules(&mut *transaction).await?;
    let expires_at = expiry(&rules, at, lifetime)?;
    crate::store::lock_access_keys(&mut *transaction, user).await?;
    let held = crate::store::active_access_keys(&mut *transaction, user, at).await?;
    if u32::try_from(held.len()).unwrap_or(u32::MAX) >= rules.keys_per_person {
        return Err(GatewayError::TooManyAccessKeys {
            limit: rules.keys_per_person,
        });
    }
    let mut random = [0_u8; 32];
    getrandom::fill(&mut random)?;
    let secret = format!("{KEY_PREFIX}{}", URL_SAFE_NO_PAD.encode(random));
    let key = AccessKey {
        id: Uuid::now_v7(),
        name: name.as_str().to_owned(),
        created_at: at,
        last_used_at: None,
        expires_at,
    };
    crate::store::insert_access_key(
        &mut *transaction,
        &NewAccessKey {
            id: key.id,
            hash: &digest(&secret),
            user,
            name,
            expires_at,
            at,
        },
    )
    .await?;
    audit(
        &mut transaction,
        Note {
            actor: Some(user),
            target: user.as_uuid(),
            key: Some(key.id),
            request_id,
            detail: format!(
                "Created access key \"{}\", valid until {}",
                key.name,
                studio_date(expires_at)
            ),
            at,
        },
    )
    .await?;
    transaction.commit().await?;
    Ok(Minted { key, secret })
}

pub async fn mine(state: &PluginState, user: UserId) -> Result<Vec<KeyCard>, GatewayError> {
    note_expired(state).await;
    let rows = store::own_keys(state.db.pool(), user, state.clock.now()).await?;
    Ok(rows
        .into_iter()
        .map(|row| KeyCard {
            key: AccessKey {
                id: row.id,
                name: row.name,
                created_at: row.created_at,
                last_used_at: row.last_used_at,
                expires_at: row.expires_at,
            },
            usage: KeyUsage {
                requests: row.requests,
                refused: row.refused,
                input_tokens: row.input_tokens,
                output_tokens: row.output_tokens,
            },
        })
        .collect())
}

pub async fn revoke_own(
    state: &PluginState,
    user: UserId,
    id: Uuid,
    request_id: &str,
) -> Result<bool, GatewayError> {
    let at = state.clock.now();
    let mut transaction = state.db.pool().begin().await?;
    let Some(name) = store::revoke_own(&mut *transaction, id, user, at).await? else {
        return Ok(false);
    };
    audit(
        &mut transaction,
        Note {
            actor: Some(user),
            target: user.as_uuid(),
            key: Some(id),
            request_id,
            detail: format!("Revoked access key \"{name}\""),
            at,
        },
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

pub fn reason(text: &str) -> Result<&str, GatewayError> {
    let reason = text.trim();
    if reason.is_empty() {
        return Err(GatewayError::InvalidRequest(
            "Say why you are revoking this key. The reason is kept with the key and in the audit log."
                .to_owned(),
        ));
    }
    if reason.chars().count() > MAX_REASON_LENGTH {
        return Err(GatewayError::InvalidRequest(format!(
            "Keep the reason to {MAX_REASON_LENGTH} characters or fewer."
        )));
    }
    Ok(reason)
}

pub async fn revoke_any(
    state: &PluginState,
    by: UserId,
    id: Uuid,
    why: &str,
    request_id: &str,
) -> Result<bool, GatewayError> {
    let why = reason(why)?;
    let at = state.clock.now();
    let mut transaction = state.db.pool().begin().await?;
    let Some((name, owner)) = store::revoke_any(&mut *transaction, id, by, why, at).await? else {
        return Ok(false);
    };
    audit(
        &mut transaction,
        Note {
            actor: Some(by),
            target: owner,
            key: Some(id),
            request_id,
            detail: format!("Revoked access key \"{name}\": {why}"),
            at,
        },
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

pub async fn revoke_disabled(state: &PluginState, user: UserId) -> Result<u64, GatewayError> {
    let at = state.clock.now();
    let mut transaction = state.db.pool().begin().await?;
    let revoked = crate::store::revoke_all_of(&mut transaction, user, at).await?;
    let keys = store::explain_revoked(&mut *transaction, user, at, DISABLED_REASON).await?;
    if keys > 0 {
        audit(
            &mut transaction,
            Note {
                actor: None,
                target: user.as_uuid(),
                key: None,
                request_id: DISABLED_REQUEST,
                detail: format!(
                    "Revoked {keys} access key{} because the account was disabled",
                    if keys == 1 { "" } else { "s" }
                ),
                at,
            },
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(revoked)
}

pub async fn held(
    state: &PluginState,
    owner: Option<Uuid>,
    wanted: Option<KeyState>,
) -> Result<HeldKeys, GatewayError> {
    note_expired(state).await;
    let now = state.clock.now();
    let mut rows = store::held_keys(
        state.db.pool(),
        owner,
        wanted,
        now,
        LISTED_AT_MOST.saturating_add(1),
    )
    .await?;
    let truncated = rows.len() > LISTED_AT_MOST;
    rows.truncate(LISTED_AT_MOST);
    Ok(HeldKeys {
        truncated,
        keys: rows
            .into_iter()
            .map(|row| HeldKey {
                id: row.id,
                name: row.name,
                owner: Owner {
                    user_id: row.user_id,
                    display_name: row.display_name,
                    email: row.email,
                    role: row.role_key,
                    role_name: row.role_name,
                    disabled: row.disabled,
                },
                state: KeyState::of(row.revoked_at, row.expires_at, now),
                created_at: row.created_at,
                last_used_at: row.last_used_at,
                expires_at: row.expires_at,
                revoked_at: row.revoked_at,
                revoked_by: row.revoked_by_name,
                revoke_reason: row.revoke_reason,
                usage: KeyUsage {
                    requests: row.requests,
                    refused: row.refused,
                    input_tokens: row.input_tokens,
                    output_tokens: row.output_tokens,
                },
            })
            .collect(),
    })
}

pub fn usage_range(
    from: Option<Date>,
    to: Option<Date>,
    now: OffsetDateTime,
) -> Result<(Date, Date), GatewayError> {
    let to = to.unwrap_or_else(|| ist_day(now));
    let from = from.unwrap_or_else(|| to.saturating_sub(time::Duration::days(DEFAULT_USAGE_DAYS)));
    if from > to {
        return Err(GatewayError::InvalidRequest(
            "The start date is after the end date. Choose a start on or before the end.".to_owned(),
        ));
    }
    if (to - from).whole_days() > MAX_USAGE_DAYS {
        return Err(GatewayError::InvalidRequest(
            "Choose a range of at most two years.".to_owned(),
        ));
    }
    Ok((from, to))
}

pub async fn usage(
    state: &PluginState,
    from: Option<Date>,
    to: Option<Date>,
) -> Result<KeyUsageReport, GatewayError> {
    let (from, to) = usage_range(from, to, state.clock.now())?;
    let mut rows = store::usage_by_key(
        state.db.pool(),
        from,
        to,
        USAGE_ROWS_AT_MOST.saturating_add(1),
    )
    .await?;
    let truncated = rows.len() > USAGE_ROWS_AT_MOST;
    rows.truncate(USAGE_ROWS_AT_MOST);
    let mut totals = KeyUsage::default();
    let mut people: BTreeMap<Uuid, PersonUsageLine> = BTreeMap::new();
    let mut by_key = Vec::with_capacity(rows.len());
    for row in rows {
        let usage = KeyUsage {
            requests: row.requests,
            refused: row.refused,
            input_tokens: row.input_tokens,
            output_tokens: row.output_tokens,
        };
        totals = totals.plus(usage);
        let person = people
            .entry(row.user_id)
            .or_insert_with(|| PersonUsageLine {
                user_id: row.user_id,
                name: row.display_name.clone(),
                role: row.role_name.clone(),
                keys: 0,
                usage: KeyUsage::default(),
            });
        person.keys = person.keys.saturating_add(1);
        person.usage = person.usage.plus(usage);
        by_key.push(KeyUsageLine {
            id: row.id,
            name: row.name,
            user_id: row.user_id,
            owner: row.display_name,
            role: row.role_name,
            usage,
        });
    }
    let mut by_person: Vec<PersonUsageLine> = people.into_values().collect();
    by_person
        .sort_by_key(|person| std::cmp::Reverse((person.usage.tokens(), person.usage.requests)));
    Ok(KeyUsageReport {
        from: from.to_string(),
        to: to.to_string(),
        totals,
        by_key,
        by_person,
        truncated,
    })
}

pub async fn guide(
    state: &PluginState,
    user: UserId,
    base_url: Option<String>,
) -> Result<KeyGuide, GatewayError> {
    let pool = state.db.pool();
    let now = state.clock.now();
    let rules = store::rules(pool).await?;
    let standing = store::standing(pool, user).await?;
    let used_today = store::tokens_on(pool, user, ist_day(now)).await?;
    Ok(KeyGuide {
        base_url,
        keys_per_person: rules.keys_per_person,
        default_lifetime_days: rules.default_lifetime_days,
        max_lifetime_days: rules.max_lifetime_days,
        requests_per_minute: rules.requests_per_minute,
        role: standing.as_ref().and_then(|found| found.role_name.clone()),
        daily_tokens: standing.and_then(|found| found.daily_tokens),
        used_today,
        resets_at: budget::resets_at(Period::Day, now),
    })
}

pub async fn settings(state: &PluginState) -> Result<KeySettings, GatewayError> {
    let pool = state.db.pool();
    Ok(KeySettings {
        rules: store::rules(pool).await?,
        role_budgets: store::role_budgets(pool).await?,
        ranges: Ranges::allowed(),
    })
}

fn switch(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn rule_changes(before: &KeyRules, after: &KeyRules) -> Vec<String> {
    let numbers = [
        (
            "default lifetime in days",
            before.default_lifetime_days,
            after.default_lifetime_days,
        ),
        (
            "longest lifetime in days",
            before.max_lifetime_days,
            after.max_lifetime_days,
        ),
        (
            "keys per person",
            before.keys_per_person,
            after.keys_per_person,
        ),
        (
            "requests per minute for each key",
            before.requests_per_minute,
            after.requests_per_minute,
        ),
    ];
    let switches = [
        (
            "class work goes before access keys",
            before.lab_priority,
            after.lab_priority,
        ),
        (
            "pause student keys during restricted labs",
            before.pause_in_restricted_labs,
            after.pause_in_restricted_labs,
        ),
    ];
    numbers
        .into_iter()
        .filter(|(_, old, new)| old != new)
        .map(|(label, old, new)| format!("{label} {old} to {new}"))
        .chain(
            switches
                .into_iter()
                .filter(|(_, old, new)| old != new)
                .map(|(label, _, new)| format!("{label} {}", switch(new))),
        )
        .collect()
}

fn budget_words(tokens: Option<i64>) -> String {
    tokens.map_or_else(|| "no limit".to_owned(), budget::grouped)
}

pub async fn save_settings(
    state: &PluginState,
    by: UserId,
    change: KeySettingsChange,
    request_id: &str,
) -> Result<KeySettings, GatewayError> {
    let rules = change.rules.check()?;
    let at = state.clock.now();
    let mut transaction = state.db.pool().begin().await?;
    let before = store::rules(&mut *transaction).await?;
    let budgets = store::role_budgets(&mut *transaction).await?;
    let mut changes = rule_changes(&before, &rules);
    store::save_rules(&mut *transaction, &rules, by, at).await?;
    for wanted in &change.role_budgets {
        let Some(known) = budgets.iter().find(|role| role.role == wanted.role) else {
            return Err(InvalidSettings(format!(
                "There is no role with the key {:?}. Reload the page and try again.",
                wanted.role
            ))
            .into());
        };
        if let Some(tokens) = wanted.daily_tokens {
            within(
                &format!("Daily access key tokens for {}", known.name),
                "tokens",
                tokens,
                DAILY_TOKENS,
            )?;
            store::save_role_budget(&mut *transaction, &known.role, tokens, by, at).await?;
        } else {
            store::delete_role_budget(&mut *transaction, &known.role).await?;
        }
        if known.daily_tokens != wanted.daily_tokens {
            changes.push(format!(
                "daily access key tokens for {} {} to {}",
                known.name,
                budget_words(known.daily_tokens),
                budget_words(wanted.daily_tokens)
            ));
        }
    }
    if !changes.is_empty() {
        audit(
            &mut transaction,
            Note {
                actor: Some(by),
                target: by.as_uuid(),
                key: None,
                request_id,
                detail: format!("Changed the access key rules: {}", changes.join("; ")),
                at,
            },
        )
        .await?;
    }
    transaction.commit().await?;
    settings(state).await
}

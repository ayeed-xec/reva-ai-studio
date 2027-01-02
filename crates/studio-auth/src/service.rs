use std::collections::{BTreeSet, HashSet};

use sqlx::{PgConnection, PgPool};
use studio_plugin::Permission;
use time::OffsetDateTime;
use tracing::warn;
use url::Url;

use crate::error::AuthError;
use crate::groups::{self, Admission, INFERENCE_ONLY, SignInRules, UnmappedAccount};
use crate::local::{self, MIN_PASSWORD_CHARS, NewLocalAccount};
use crate::oidc::id_token::VerifiedIdentity;
use crate::oidc::{AuthorizationRequest, OidcClient};
use crate::pkce::PkceVerifier;
use crate::roles::{self, RoleId, RoleKey, RoleScope};
use crate::secret::SecretString;
use crate::session::{NewSession, Principal, SESSION_LIFETIME, SIGN_IN_LIFETIME, SessionToken};
use crate::store::{self, SignInAttempt, UserProfile};
use crate::token::{random_url_safe, sha256};
use crate::user::{UserId, UserSummary};

pub struct OidcSignIn {
    pub client: OidcClient,
    pub admission: Admission,
}

pub struct SignInRedirect {
    pub state: String,
    pub url: Url,
}

pub struct ProviderCallback<'a> {
    pub browser_state: Option<&'a str>,
    pub returned_state: &'a str,
    pub code: &'a str,
    pub request_id: &'a str,
}

pub async fn begin_oidc_sign_in(
    pool: &PgPool,
    sign_in: &OidcSignIn,
    now: OffsetDateTime,
) -> Result<SignInRedirect, AuthError> {
    let state = random_url_safe()?;
    let nonce = random_url_safe()?;
    let verifier = PkceVerifier::generate()?;
    let url = sign_in.client.authorization_url(&AuthorizationRequest {
        state: &state,
        nonce: &nonce,
        verifier: &verifier,
    });
    let attempt = SignInAttempt {
        nonce,
        pkce_verifier: verifier.as_str().to_owned(),
        expires_at: now + SIGN_IN_LIFETIME,
    };
    store::insert_sign_in_attempt(pool, &sha256(&state), &attempt).await?;
    Ok(SignInRedirect { state, url })
}

pub async fn verify_callback(
    pool: &PgPool,
    sign_in: &OidcSignIn,
    callback: &ProviderCallback<'_>,
    now: OffsetDateTime,
) -> Result<VerifiedIdentity, AuthError> {
    if callback.browser_state != Some(callback.returned_state) {
        return Err(AuthError::SignInMismatch);
    }
    let attempt = store::take_sign_in_attempt(pool, &sha256(callback.returned_state))
        .await?
        .filter(|attempt| attempt.expires_at > now)
        .ok_or(AuthError::SignInExpired)?;
    let verifier = PkceVerifier::from_stored(attempt.pkce_verifier);
    let id_token = sign_in
        .client
        .exchange_code(callback.code, &verifier)
        .await?;
    Ok(sign_in
        .client
        .verify(&id_token, &attempt.nonce, now)
        .await?)
}

pub async fn finish_oidc_sign_in(
    pool: &PgPool,
    sign_in: &OidcSignIn,
    password_accounts: &[String],
    callback: ProviderCallback<'_>,
    now: OffsetDateTime,
) -> Result<NewSession, AuthError> {
    let identity = verify_callback(pool, sign_in, &callback, now).await?;
    admit(
        pool,
        &sign_in.admission,
        sign_in.client.issuer().as_str(),
        &identity,
        password_accounts,
        callback.request_id,
        now,
    )
    .await
}

pub async fn admit(
    pool: &PgPool,
    admission: &Admission,
    issuer: &str,
    identity: &VerifiedIdentity,
    password_accounts: &[String],
    request_id: &str,
    now: OffsetDateTime,
) -> Result<NewSession, AuthError> {
    let (rules, group_roles) = check_admission(pool, admission, identity).await?;
    let mut transaction = pool.begin().await?;
    let known_user = store::find_oidc_user(&mut *transaction, issuer, &identity.subject).await?;
    let mut email = identity.email.as_deref();
    let added_user = match (known_user, email) {
        (None, Some(address)) => {
            let added = store::find_added_user(&mut *transaction, address).await?;
            if added.is_some() && !identity.email_verified {
                warn!(
                    subject = %identity.subject,
                    "a first sign-in carries the email of a person an administrator added, but the identity provider did not say the email is verified; they become a new person with the default role instead. Turn on the optional claim xms_edov in the Entra app registration"
                );
                email = None;
                None
            } else if added.is_none() && identity.email_verified {
                match password_accounts
                    .iter()
                    .find(|username| username.eq_ignore_ascii_case(address))
                {
                    Some(username) => store::find_local_account(&mut *transaction, username)
                        .await?
                        .map(|account| account.user_id),
                    None => None,
                }
            } else {
                added
            }
        }
        _ => None,
    };
    let profile = UserProfile {
        display_name: &identity.display_name,
        email,
    };
    let user_id = if let Some(user_id) = known_user.or(added_user) {
        store::update_user(&mut *transaction, user_id, &profile).await?;
        user_id
    } else {
        let user_id = UserId::generate();
        store::insert_user(&mut *transaction, user_id, &profile).await?;
        user_id
    };
    if known_user.is_none() {
        store::insert_oidc_identity(&mut *transaction, issuer, &identity.subject, user_id).await?;
    }
    if store::is_disabled(&mut *transaction, user_id).await? {
        return Err(AuthError::Disabled);
    }
    let mut wanted = group_roles.unwrap_or_default();
    if wanted.is_empty() && !store::holds_own_global_role(&mut *transaction, user_id, now).await? {
        wanted.extend(default_role(&mut transaction, &rules.default_role).await?);
    }
    roles::sync_directory(&mut transaction, user_id, &wanted, request_id, now).await?;
    let session = start_session(&mut transaction, user_id, now).await?;
    transaction.commit().await?;
    Ok(session)
}

pub(crate) async fn check_admission(
    pool: &PgPool,
    admission: &Admission,
    identity: &VerifiedIdentity,
) -> Result<(SignInRules, Option<BTreeSet<RoleKey>>), AuthError> {
    let rules = groups::rules(pool).await?;
    admission
        .accept_email(
            &rules.accepted_domains,
            identity.email.as_deref(),
            identity.email_verified,
        )
        .inspect_err(|refused| {
            if refused.reason == UnmappedAccount::EmailNotConfirmed {
                warn!(
                    subject = %identity.subject,
                    "sign-in refused: the identity provider did not say the email is verified, so it cannot be checked against the accepted email domains. Turn on the optional claim xms_edov in the Entra app registration"
                );
            } else {
                warn!(reason = %refused.reason, "sign-in refused");
            }
        })?;
    let stored = groups::stored_groups(pool).await?;
    let group_roles = admission
        .roles_for(&identity.groups, stored.as_ref())
        .inspect_err(|refused| warn!(reason = %refused.reason, "sign-in refused"))?;
    Ok((rules, group_roles))
}

async fn default_role(
    connection: &mut PgConnection,
    configured: &str,
) -> Result<Option<RoleKey>, sqlx::Error> {
    for key in [configured, INFERENCE_ONLY] {
        if store::is_global_role(&mut *connection, key).await? {
            return Ok(RoleKey::try_from(key.to_owned()).ok());
        }
        warn!(
            role = key,
            "the default role for people in no mapped group does not exist"
        );
    }
    Ok(None)
}

pub async fn set_local_password(
    pool: &PgPool,
    username: &str,
    password: SecretString,
) -> Result<bool, AuthError> {
    if password.expose().chars().count() < MIN_PASSWORD_CHARS {
        return Err(AuthError::PasswordTooShort(MIN_PASSWORD_CHARS));
    }
    let password_hash = tokio::task::spawn_blocking(move || local::hash_password(&password))
        .await?
        .map_err(AuthError::PasswordHash)?;
    Ok(store::set_password_hash(pool, username, &password_hash).await?)
}

pub async fn sign_in_local(
    pool: &PgPool,
    username: &str,
    password: SecretString,
    now: OffsetDateTime,
) -> Result<NewSession, AuthError> {
    let account = store::find_local_account(pool, username).await?;
    let stored_hash = account
        .as_ref()
        .map(|account| account.password_hash.clone());
    let matches = tokio::task::spawn_blocking(move || {
        local::password_matches(&password, stored_hash.as_deref())
    })
    .await?
    .map_err(AuthError::PasswordHash)?;
    let account = account
        .filter(|_| matches)
        .ok_or(AuthError::WrongCredentials)?;
    if account.disabled {
        return Err(AuthError::Disabled);
    }
    let mut connection = pool.acquire().await?;
    start_session(&mut connection, account.user_id, now).await
}

pub async fn create_local_account(
    pool: &PgPool,
    account: NewLocalAccount,
    now: OffsetDateTime,
) -> Result<UserId, AuthError> {
    insert_local(pool, account, false, now).await
}

pub async fn create_emergency_account(
    pool: &PgPool,
    account: NewLocalAccount,
    now: OffsetDateTime,
) -> Result<UserId, AuthError> {
    insert_local(pool, account, true, now).await
}

pub async fn is_emergency_account(pool: &PgPool, username: &str) -> Result<bool, AuthError> {
    Ok(store::is_emergency_account(pool, username)
        .await?
        .unwrap_or(false))
}

pub async fn refuse_local(password: SecretString) -> Result<AuthError, AuthError> {
    tokio::task::spawn_blocking(move || local::password_matches(&password, None))
        .await?
        .map_err(AuthError::PasswordHash)?;
    Ok(AuthError::WrongCredentials)
}

async fn insert_local(
    pool: &PgPool,
    account: NewLocalAccount,
    emergency: bool,
    now: OffsetDateTime,
) -> Result<UserId, AuthError> {
    let username = account.username.trim().to_owned();
    let display_name = account.display_name.trim().to_owned();
    if username.is_empty() {
        return Err(AuthError::BlankField("username"));
    }
    if display_name.is_empty() {
        return Err(AuthError::BlankField("display name"));
    }
    if account.password.expose().chars().count() < MIN_PASSWORD_CHARS {
        return Err(AuthError::PasswordTooShort(MIN_PASSWORD_CHARS));
    }
    let password = account.password;
    let password_hash = tokio::task::spawn_blocking(move || local::hash_password(&password))
        .await?
        .map_err(AuthError::PasswordHash)?;
    let user_id = UserId::generate();
    let profile = UserProfile {
        display_name: &display_name,
        email: None,
    };
    let mut transaction = pool.begin().await?;
    store::insert_user(&mut *transaction, user_id, &profile).await?;
    store::insert_local_account(&mut *transaction, user_id, &username, &password_hash)
        .await
        .map_err(|error| {
            if error
                .as_database_error()
                .is_some_and(sqlx::error::DatabaseError::is_unique_violation)
            {
                AuthError::UsernameTaken(username.clone())
            } else {
                AuthError::Database(error)
            }
        })?;
    if emergency {
        store::mark_emergency_account(&mut *transaction, user_id).await?;
    }
    roles::give_system_role(&mut transaction, user_id, account.persona, now).await?;
    transaction.commit().await?;
    Ok(user_id)
}

pub async fn local_account(pool: &PgPool, username: &str) -> Result<Option<UserId>, AuthError> {
    Ok(store::find_local_account(pool, username)
        .await?
        .map(|account| account.user_id))
}

pub async fn principal(
    pool: &PgPool,
    token: &SessionToken,
    now: OffsetDateTime,
) -> Result<Option<Principal>, AuthError> {
    Ok(store::find_principal(pool, &token.hash(), now).await?)
}

pub async fn principal_of_user(
    pool: &PgPool,
    user_id: UserId,
    now: OffsetDateTime,
) -> Result<Option<Principal>, AuthError> {
    Ok(store::find_principal_of_user(pool, user_id, now).await?)
}

pub async fn is_turned_off(pool: &PgPool, user: uuid::Uuid) -> Result<bool, AuthError> {
    Ok(store::is_turned_off(pool, user).await?)
}

pub async fn user_with_email(pool: &PgPool, email: &str) -> Result<Option<uuid::Uuid>, AuthError> {
    Ok(store::user_with_email(pool, email).await?)
}

pub async fn email_of(pool: &PgPool, user: uuid::Uuid) -> Result<Option<String>, AuthError> {
    Ok(store::email_of(pool, user).await?)
}

pub async fn users(pool: &PgPool) -> Result<Vec<UserSummary>, AuthError> {
    Ok(store::list_users(pool).await?)
}

pub async fn roles_granting(
    pool: &PgPool,
    permission: Permission,
) -> Result<HashSet<RoleId>, AuthError> {
    Ok(roles::roles(pool)
        .await?
        .into_iter()
        .filter(|role| {
            role.scope == RoleScope::Global
                && role
                    .permissions
                    .iter()
                    .any(|name| name == permission.name())
        })
        .map(|role| role.id)
        .collect())
}

pub async fn set_disabled(
    pool: &PgPool,
    user_id: UserId,
    disabled: bool,
    now: OffsetDateTime,
) -> Result<bool, AuthError> {
    let mut transaction = pool.begin().await?;
    let found = store::set_disabled(&mut *transaction, user_id, disabled.then_some(now)).await?;
    if disabled && found {
        store::delete_sessions_of(&mut *transaction, user_id).await?;
        let payload = serde_json::to_value(studio_plugin::events::DisabledAccountJob {
            user: studio_plugin::UserId::from_uuid(user_id.as_uuid()),
        })
        .map_err(|error| AuthError::Database(sqlx::Error::Encode(Box::new(error))))?;
        let key = format!("{}:{}", user_id.as_uuid(), now.unix_timestamp_nanos());
        for kind in studio_plugin::events::DISABLED_ACCOUNT_JOBS {
            studio_db::store::enqueue_job(
                &mut *transaction,
                &studio_db::jobs::NewJob {
                    id: studio_db::jobs::JobId::generate(),
                    kind,
                    idempotency_key: &key,
                    payload: &payload,
                    max_attempts: std::num::NonZeroU32::MIN.saturating_add(19),
                    run_at: now,
                },
            )
            .await
            .map_err(|error| AuthError::Database(sqlx::Error::Protocol(error.to_string())))?;
        }
    }
    transaction.commit().await?;
    Ok(found)
}

pub async fn sign_out(pool: &PgPool, token: &SessionToken) -> Result<(), AuthError> {
    Ok(store::delete_session(pool, &token.hash()).await?)
}

pub async fn delete_expired_sessions(
    pool: &PgPool,
    now: OffsetDateTime,
    batch: u32,
) -> Result<u64, AuthError> {
    let limit = i64::from(batch.max(1));
    let mut total = 0;
    loop {
        let deleted = store::delete_expired_sessions(pool, now, limit).await?;
        total += deleted;
        if deleted < limit.unsigned_abs() {
            return Ok(total);
        }
    }
}

async fn start_session(
    connection: &mut PgConnection,
    user_id: UserId,
    now: OffsetDateTime,
) -> Result<NewSession, AuthError> {
    let token = SessionToken::generate()?;
    let expires_at = now + SESSION_LIFETIME;
    store::insert_session(&mut *connection, &token.hash(), user_id, expires_at, now).await?;
    store::record_sign_in(&mut *connection, user_id, now).await?;
    Ok(NewSession {
        token,
        expires_at,
        user_id,
    })
}

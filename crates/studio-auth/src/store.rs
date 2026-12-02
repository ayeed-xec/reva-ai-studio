use sqlx::PgExecutor;
use time::OffsetDateTime;

use crate::persona::Persona;
use crate::session::Principal;
use crate::user::{UserId, UserSummary};

pub(crate) struct SignInAttempt {
    pub nonce: String,
    pub pkce_verifier: String,
    pub expires_at: OffsetDateTime,
}

pub(crate) struct LocalAccount {
    pub user_id: UserId,
    pub password_hash: String,
}

pub(crate) struct UserProfile<'a> {
    pub persona: Persona,
    pub display_name: &'a str,
    pub email: Option<&'a str>,
}

pub(crate) async fn insert_sign_in_attempt(
    executor: impl PgExecutor<'_>,
    state_hash: &[u8],
    attempt: &SignInAttempt,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO sign_in_attempts (state_hash, nonce, pkce_verifier, expires_at)
         VALUES ($1, $2, $3, $4)",
        state_hash,
        attempt.nonce,
        attempt.pkce_verifier,
        attempt.expires_at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn take_sign_in_attempt(
    executor: impl PgExecutor<'_>,
    state_hash: &[u8],
) -> Result<Option<SignInAttempt>, sqlx::Error> {
    sqlx::query_as!(
        SignInAttempt,
        "DELETE FROM sign_in_attempts WHERE state_hash = $1
         RETURNING nonce, pkce_verifier, expires_at",
        state_hash,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn find_oidc_user(
    executor: impl PgExecutor<'_>,
    issuer: &str,
    subject: &str,
) -> Result<Option<UserId>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT user_id AS "user_id: UserId" FROM oidc_identities
           WHERE issuer = $1 AND subject = $2"#,
        issuer,
        subject,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn insert_user(
    executor: impl PgExecutor<'_>,
    user_id: UserId,
    profile: &UserProfile<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO users (id, persona, display_name, email) VALUES ($1, $2, $3, $4)",
        user_id.as_uuid(),
        profile.persona as Persona,
        profile.display_name,
        profile.email,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn update_user(
    executor: impl PgExecutor<'_>,
    user_id: UserId,
    profile: &UserProfile<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE users SET persona = $2, display_name = $3, email = $4, updated_at = now()
         WHERE id = $1",
        user_id.as_uuid(),
        profile.persona as Persona,
        profile.display_name,
        profile.email,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn insert_oidc_identity(
    executor: impl PgExecutor<'_>,
    issuer: &str,
    subject: &str,
    user_id: UserId,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO oidc_identities (issuer, subject, user_id) VALUES ($1, $2, $3)",
        issuer,
        subject,
        user_id.as_uuid(),
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn insert_local_account(
    executor: impl PgExecutor<'_>,
    user_id: UserId,
    username: &str,
    password_hash: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO local_accounts (user_id, username, password_hash) VALUES ($1, $2, $3)",
        user_id.as_uuid(),
        username,
        password_hash,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn find_local_account(
    executor: impl PgExecutor<'_>,
    username: &str,
) -> Result<Option<LocalAccount>, sqlx::Error> {
    sqlx::query_as!(
        LocalAccount,
        r#"SELECT user_id AS "user_id: UserId", password_hash FROM local_accounts
           WHERE username = $1"#,
        username,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn insert_session(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
    user_id: UserId,
    expires_at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO sessions (token_hash, user_id, expires_at) VALUES ($1, $2, $3)",
        token_hash,
        user_id.as_uuid(),
        expires_at,
    )
    .execute(executor)
    .await
    .map(drop)
}

pub(crate) async fn find_principal(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
    now: OffsetDateTime,
) -> Result<Option<Principal>, sqlx::Error> {
    sqlx::query_as!(
        Principal,
        r#"SELECT users.id AS "user_id: UserId", users.display_name,
                  users.persona AS "persona: Persona"
           FROM sessions JOIN users ON users.id = sessions.user_id
           WHERE sessions.token_hash = $1 AND sessions.expires_at > $2"#,
        token_hash,
        now,
    )
    .fetch_optional(executor)
    .await
}

pub(crate) async fn delete_session(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM sessions WHERE token_hash = $1", token_hash)
        .execute(executor)
        .await
        .map(drop)
}

pub(crate) async fn list_users(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<UserSummary>, sqlx::Error> {
    sqlx::query_as!(
        UserSummary,
        r#"SELECT users.id AS "id: UserId", users.display_name,
                  users.persona AS "persona: Persona", users.email,
                  local_accounts.username AS "username?", users.created_at
           FROM users LEFT JOIN local_accounts ON local_accounts.user_id = users.id
           ORDER BY users.display_name, users.id"#,
    )
    .fetch_all(executor)
    .await
}

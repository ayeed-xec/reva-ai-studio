pub mod provider;

use std::error::Error;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use axum::Router;
use jsonwebtoken::jwk::JwkSet;
use serde::Deserialize;
use sqlx::PgPool;
use studio_auth::config::{IdentityConfig, OidcConfig};
use studio_auth::groups::{self, AcceptedDomains, SignInRules};
use studio_auth::http::{AuthState, routes};
use studio_auth::roles::RoleKey;
use studio_auth::user::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

pub type TestResult<T = ()> = Result<T, Box<dyn Error>>;

pub fn auth_app(state: AuthState) -> Router {
    routes(state)
        .into_iter()
        .fold(Router::new(), |app, (path, handler)| {
            app.route(path, handler)
        })
}

pub const CLIENT_ID: &str = "fixture-client-id";
pub const FIXTURE_ISSUER: &str = "https://login.example.org/fixture-tenant/v2.0";
pub const FIXTURE_NONCE: &str = "fixture-nonce";
pub const ACCESS_CONTACT: &str = "the RACE lab office";
pub const STUDENT_GROUPS: &str = r#""fixture-group-students" = "student""#;

#[derive(Deserialize)]
pub struct IdTokens {
    pub valid: String,
    pub other_audience: String,
    pub other_issuer: String,
    pub forged_signature: String,
    pub unknown_key: String,
    pub symmetric_algorithm: String,
    pub without_name: String,
    pub group_overage: String,
}

pub fn id_tokens() -> TestResult<IdTokens> {
    Ok(serde_json::from_str(include_str!(
        "../../fixtures/entra/id_tokens.json"
    ))?)
}

pub fn published_keys() -> TestResult<JwkSet> {
    Ok(serde_json::from_str(include_str!(
        "../../fixtures/entra/jwks.json"
    ))?)
}

pub fn fixture_time(seconds_after_issue: i64) -> TestResult<OffsetDateTime> {
    Ok(OffsetDateTime::from_unix_timestamp(
        1_767_225_600 + seconds_after_issue,
    )?)
}

pub fn oidc_config(issuer: &str, groups: &str) -> TestResult<OidcConfig> {
    let secret_file = write_file("fixture-client-secret\n", 0o600)?;
    let toml = format!(
        r#"
adapter = "oidc"
issuer = "{issuer}"
client_id = "{CLIENT_ID}"
client_secret_file = "{}"
access_contact = "{ACCESS_CONTACT}"

[groups]
{groups}
"#,
        secret_file.display()
    );
    match toml::from_str::<IdentityConfig>(&toml)? {
        IdentityConfig::Oidc(config) => Ok(config),
        IdentityConfig::Local(_) => Err("fixture configuration parsed as local accounts".into()),
    }
}

pub fn write_file(contents: &str, mode: u32) -> TestResult<PathBuf> {
    let path = std::env::temp_dir().join(format!("studio-auth-{}", Uuid::new_v4()));
    fs::write(&path, contents)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(mode))?;
    Ok(path)
}

pub async fn settings_admin(pool: &PgPool) -> TestResult<UserId> {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, 'Fixture settings admin')")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(UserId::from_uuid(id))
}

pub async fn save_rules(pool: &PgPool, domains: &[&str], default_role: &str) -> TestResult {
    let by = settings_admin(pool).await?;
    let rules = SignInRules {
        accepted_domains: AcceptedDomains::try_from(
            domains
                .iter()
                .map(|domain| (*domain).to_owned())
                .collect::<Vec<_>>(),
        )?,
        default_role: default_role.to_owned(),
    };
    groups::save_rules(pool, &rules, by, OffsetDateTime::now_utc()).await?;
    Ok(())
}

pub async fn accept_any_email(pool: &PgPool) -> TestResult {
    save_rules(pool, &[], groups::INFERENCE_ONLY).await
}

pub async fn map_group(pool: &PgPool, group: &str, role: &str) -> TestResult {
    let by = settings_admin(pool).await?;
    let role = RoleKey::try_from(role.to_owned())?;
    groups::map_group(pool, group, &role, by, OffsetDateTime::now_utc()).await?;
    Ok(())
}

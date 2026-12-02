pub mod provider;

use std::error::Error;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use axum::Router;
use jsonwebtoken::jwk::JwkSet;
use serde::Deserialize;
use studio_auth::config::{IdentityConfig, OidcConfig};
use studio_auth::http::{AuthState, routes};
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

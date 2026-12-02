use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;

use crate::token::TokenError;

pub(crate) const TOKEN_LIFETIME_SECONDS: i64 = 60;
const CLOCK_LEEWAY_SECONDS: i64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Persona {
    Student,
    Faculty,
    Researcher,
    Admin,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    pub user_id: String,
    pub persona: Persona,
    pub permissions: Vec<String>,
    pub request_id: String,
}

impl Caller {
    pub fn holds(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    persona: Persona,
    permissions: Vec<String>,
    request_id: String,
    iat: i64,
    exp: i64,
}

pub(crate) fn caller_from_claims(
    claims: Map<String, Value>,
    issuer: &str,
    audience: &str,
    now: OffsetDateTime,
) -> Result<Caller, TokenError> {
    if claims.get("iss").and_then(Value::as_str) != Some(issuer) {
        return Err(TokenError::WrongIssuer);
    }
    if claims.get("aud").and_then(Value::as_str) != Some(audience) {
        return Err(TokenError::WrongAudience);
    }
    let claims: Claims =
        serde_json::from_value(Value::Object(claims)).map_err(|_| TokenError::InvalidClaims)?;
    if claims.sub.is_empty() || claims.request_id.is_empty() {
        return Err(TokenError::InvalidClaims);
    }
    let lifetime = claims
        .exp
        .checked_sub(claims.iat)
        .ok_or(TokenError::LifetimeTooLong)?;
    if !(1..=TOKEN_LIFETIME_SECONDS).contains(&lifetime) {
        return Err(TokenError::LifetimeTooLong);
    }
    let now = now.unix_timestamp();
    if claims.iat > now.saturating_add(CLOCK_LEEWAY_SECONDS) {
        return Err(TokenError::NotYetValid);
    }
    if claims.exp < now.saturating_sub(CLOCK_LEEWAY_SECONDS) {
        return Err(TokenError::Expired);
    }
    Ok(Caller {
        user_id: claims.sub,
        persona: claims.persona,
        permissions: claims.permissions,
        request_id: claims.request_id,
    })
}

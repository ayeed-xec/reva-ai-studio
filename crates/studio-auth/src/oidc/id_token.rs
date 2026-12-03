use jsonwebtoken::errors::{Error as JwtError, ErrorKind};
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::Deserialize;
use time::OffsetDateTime;

use crate::config::IssuerUrl;
use crate::groups::GroupClaim;

const CLOCK_SKEW_SECONDS: i64 = 300;

pub struct IdTokenVerifier {
    issuer: IssuerUrl,
    client_id: String,
    keys: JwkSet,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedIdentity {
    pub subject: String,
    pub display_name: String,
    pub email: Option<String>,
    pub email_verified: bool,
    pub groups: GroupClaim,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    exp: i64,
    nbf: Option<i64>,
    nonce: Option<String>,
    name: Option<String>,
    email: Option<String>,
    email_verified: Option<serde_json::Value>,
    xms_edov: Option<serde_json::Value>,
    groups: Option<Vec<String>>,
    #[serde(rename = "_claim_names")]
    claim_names: Option<ClaimNames>,
}

#[derive(Deserialize)]
struct ClaimNames {
    groups: Option<String>,
}

impl IdTokenVerifier {
    #[must_use]
    pub fn new(issuer: IssuerUrl, client_id: String, keys: JwkSet) -> Self {
        Self {
            issuer,
            client_id,
            keys,
        }
    }

    pub(crate) fn replace_keys(&mut self, keys: JwkSet) {
        self.keys = keys;
    }

    pub fn verify(
        &self,
        token: &str,
        expected_nonce: &str,
        now: OffsetDateTime,
    ) -> Result<VerifiedIdentity, IdTokenError> {
        let claims = self.decode_signed(token)?;
        let now = now.unix_timestamp();
        if now > claims.exp.saturating_add(CLOCK_SKEW_SECONDS) {
            return Err(IdTokenError::Expired);
        }
        if claims
            .nbf
            .is_some_and(|not_before| now.saturating_add(CLOCK_SKEW_SECONDS) < not_before)
        {
            return Err(IdTokenError::NotYetValid);
        }
        if claims.nonce.as_deref() != Some(expected_nonce) {
            return Err(IdTokenError::NonceMismatch);
        }
        let display_name = claims
            .name
            .filter(|name| !name.trim().is_empty())
            .ok_or(IdTokenError::MissingName)?;
        let groups = match (
            claims.groups,
            claims.claim_names.and_then(|names| names.groups),
        ) {
            (Some(groups), _) => GroupClaim::Listed(groups),
            (None, Some(_)) => GroupClaim::TooManyToList,
            (None, None) => GroupClaim::Listed(Vec::new()),
        };
        let email_verified = said_verified(claims.email_verified.as_ref())
            || said_verified(claims.xms_edov.as_ref());
        Ok(VerifiedIdentity {
            subject: claims.sub,
            display_name,
            email: claims.email.filter(|_| {
                !said_unverified(claims.email_verified.as_ref())
                    && !said_unverified(claims.xms_edov.as_ref())
            }),
            email_verified,
            groups,
        })
    }

    fn decode_signed(&self, token: &str) -> Result<Claims, IdTokenError> {
        let header = decode_header(token).map_err(|_| IdTokenError::Malformed)?;
        if header.alg != Algorithm::RS256 {
            return Err(IdTokenError::UnsupportedAlgorithm(header.alg));
        }
        let key_id = header.kid.ok_or(IdTokenError::MissingKeyId)?;
        let jwk = self
            .keys
            .find(&key_id)
            .ok_or_else(|| IdTokenError::UnknownKey(key_id.clone()))?;
        let key = DecodingKey::from_jwk(jwk).map_err(|_| IdTokenError::UnusableKey(key_id))?;
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_issuer(&[self.issuer.as_str()]);
        validation.set_audience(&[self.client_id.as_str()]);
        validation.set_required_spec_claims(&["iss", "aud", "sub", "exp"]);
        validation.validate_exp = false;
        decode::<Claims>(token, &key, &validation)
            .map(|data| data.claims)
            .map_err(|error| IdTokenError::from_jwt(&error))
    }
}

fn said_unverified(claim: Option<&serde_json::Value>) -> bool {
    match claim {
        Some(serde_json::Value::Bool(verified)) => !verified,
        Some(serde_json::Value::String(verified)) => verified.eq_ignore_ascii_case("false"),
        _ => false,
    }
}

fn said_verified(claim: Option<&serde_json::Value>) -> bool {
    match claim {
        Some(serde_json::Value::Bool(verified)) => *verified,
        Some(serde_json::Value::String(verified)) => verified.eq_ignore_ascii_case("true"),
        _ => false,
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum IdTokenError {
    #[error("the id token is not a well-formed signed token")]
    Malformed,
    #[error("the id token is signed with {0:?}; only RS256 is accepted")]
    UnsupportedAlgorithm(Algorithm),
    #[error("the id token does not name its signing key")]
    MissingKeyId,
    #[error("the id token is signed with key `{0}`, which the identity provider does not publish")]
    UnknownKey(String),
    #[error("the identity provider's key `{0}` cannot be used to check signatures")]
    UnusableKey(String),
    #[error("the id token's signature does not match the identity provider's key")]
    BadSignature,
    #[error("the id token was issued by a different identity provider")]
    WrongIssuer,
    #[error("the id token was issued for a different application")]
    WrongAudience,
    #[error("the id token is missing the `{0}` claim")]
    MissingClaim(String),
    #[error("the id token has expired")]
    Expired,
    #[error("the id token is not valid yet; check the server clock")]
    NotYetValid,
    #[error("the id token does not belong to the sign-in this browser started")]
    NonceMismatch,
    #[error("the id token carries no display name; the `profile` scope must be granted")]
    MissingName,
}

impl IdTokenError {
    fn from_jwt(error: &JwtError) -> Self {
        match error.kind() {
            ErrorKind::InvalidSignature => Self::BadSignature,
            ErrorKind::InvalidIssuer => Self::WrongIssuer,
            ErrorKind::InvalidAudience => Self::WrongAudience,
            ErrorKind::MissingRequiredClaim(claim) => Self::MissingClaim(claim.clone()),
            _ => Self::Malformed,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{said_unverified, said_verified};

    #[test]
    fn an_email_the_provider_marks_unverified_is_not_used_to_find_a_person() {
        assert!(said_unverified(Some(&json!(false))));
        assert!(said_unverified(Some(&json!("False"))));
        assert!(!said_unverified(Some(&json!(true))));
        assert!(!said_unverified(Some(&json!("true"))));
        assert!(!said_unverified(None));
    }

    #[test]
    fn only_a_claim_that_says_true_marks_an_email_verified() {
        assert!(said_verified(Some(&json!(true))));
        assert!(said_verified(Some(&json!("True"))));
        assert!(!said_verified(Some(&json!(false))));
        assert!(!said_verified(Some(&json!("1"))));
        assert!(!said_verified(None));
    }
}

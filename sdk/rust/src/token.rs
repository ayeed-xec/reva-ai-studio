use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use serde::{Deserialize, Serialize};

pub const LEEWAY_SECONDS: i64 = 5;
pub const MAX_LIFETIME_SECONDS: i64 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Persona {
    Student,
    Faculty,
    Researcher,
    Admin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TokenRejection {
    #[error("the request token is not a well-formed token")]
    Malformed,
    #[error("the request token is not signed with EdDSA")]
    UnsupportedAlgorithm,
    #[error("the request token names a key the host has not published")]
    UnknownKey,
    #[error("the request token's signature does not verify")]
    BadSignature,
    #[error("the request token was issued by another host")]
    WrongIssuer,
    #[error("the request token was issued for another extension")]
    WrongAudience,
    #[error("the request token has expired")]
    Expired,
    #[error("the request token is not valid yet")]
    NotYetValid,
    #[error("the request token lives longer than 60 seconds")]
    LifetimeTooLong,
    #[error("the request token claims a permission the installation was not approved for")]
    PermissionNotApproved,
    #[error("the request token was already used")]
    Replayed,
}

impl TokenRejection {
    pub fn code(self) -> &'static str {
        match self {
            Self::Malformed => "malformed",
            Self::UnsupportedAlgorithm => "unsupported_algorithm",
            Self::UnknownKey => "unknown_key",
            Self::BadSignature => "bad_signature",
            Self::WrongIssuer => "wrong_issuer",
            Self::WrongAudience => "wrong_audience",
            Self::Expired => "expired",
            Self::NotYetValid => "not_yet_valid",
            Self::LifetimeTooLong => "lifetime_too_long",
            Self::PermissionNotApproved => "permission_not_approved",
            Self::Replayed => "replayed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claims {
    pub iss: String,
    pub aud: String,
    pub sub: String,
    pub installation_id: String,
    pub persona: Persona,
    pub permissions: Vec<String>,
    pub jti: String,
    pub iat: i64,
    pub exp: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestContext {
    pub user_id: String,
    pub installation_id: String,
    pub persona: Persona,
    pub permissions: BTreeSet<String>,
    pub request_id: String,
    pub expires_at: i64,
}

impl RequestContext {
    pub fn holds(&self, permission: &str) -> bool {
        self.permissions.contains(permission)
    }
}

#[derive(Debug, Default)]
pub struct SeenTokens {
    seen: Mutex<HashMap<String, i64>>,
}

impl SeenTokens {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn claim(&self, context: &RequestContext, now: i64) -> Result<(), TokenRejection> {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.retain(|_, expiry| *expiry >= now);
        if seen.contains_key(&context.request_id) {
            return Err(TokenRejection::Replayed);
        }
        seen.insert(
            context.request_id.clone(),
            context.expires_at.saturating_add(LEEWAY_SECONDS),
        );
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Jwk {
    pub kty: String,
    pub crv: String,
    pub x: String,
    pub kid: String,
    pub alg: String,
    #[serde(rename = "use")]
    pub usage: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeySet {
    pub keys: Vec<Jwk>,
}

#[derive(Deserialize)]
struct Header {
    alg: Option<String>,
    kid: Option<String>,
}

#[derive(Clone, Debug)]
pub struct TokenVerifier {
    issuer: String,
    audience: String,
    approved: BTreeSet<String>,
    keys: HashMap<String, Vec<u8>>,
}

impl TokenVerifier {
    pub fn new(
        issuer: impl Into<String>,
        audience: impl Into<String>,
        approved_permissions: impl IntoIterator<Item = impl Into<String>>,
        key_set: &KeySet,
    ) -> Self {
        let keys = key_set
            .keys
            .iter()
            .filter(|key| key.kty == "OKP" && key.crv == "Ed25519")
            .filter_map(|key| Some((key.kid.clone(), URL_SAFE_NO_PAD.decode(&key.x).ok()?)))
            .collect();
        Self {
            issuer: issuer.into(),
            audience: audience.into(),
            approved: approved_permissions.into_iter().map(Into::into).collect(),
            keys,
        }
    }

    pub fn verify(&self, token: &str, now: i64) -> Result<RequestContext, TokenRejection> {
        let mut segments = token.split('.');
        let (Some(header), Some(payload), Some(signature), None) = (
            segments.next(),
            segments.next(),
            segments.next(),
            segments.next(),
        ) else {
            return Err(TokenRejection::Malformed);
        };
        let header_bytes = decode_segment(header)?;
        let payload_bytes = decode_segment(payload)?;
        let signature_bytes = decode_segment(signature)?;
        let parsed: Header =
            serde_json::from_slice(&header_bytes).map_err(|_| TokenRejection::Malformed)?;
        if parsed.alg.as_deref() != Some("EdDSA") {
            return Err(TokenRejection::UnsupportedAlgorithm);
        }
        let key = parsed
            .kid
            .and_then(|kid| self.keys.get(&kid))
            .ok_or(TokenRejection::UnknownKey)?;
        let signing_input = format!("{header}.{payload}");
        UnparsedPublicKey::new(&ED25519, key)
            .verify(signing_input.as_bytes(), &signature_bytes)
            .map_err(|_| TokenRejection::BadSignature)?;
        let claims: Claims =
            serde_json::from_slice(&payload_bytes).map_err(|_| TokenRejection::Malformed)?;
        if claims.exp <= claims.iat {
            return Err(TokenRejection::Malformed);
        }
        self.check(&claims, now)?;
        Ok(RequestContext {
            user_id: claims.sub,
            installation_id: claims.installation_id,
            persona: claims.persona,
            permissions: claims.permissions.into_iter().collect(),
            request_id: claims.jti,
            expires_at: claims.exp,
        })
    }

    fn check(&self, claims: &Claims, now: i64) -> Result<(), TokenRejection> {
        if claims.iss != self.issuer {
            return Err(TokenRejection::WrongIssuer);
        }
        if claims.aud != self.audience {
            return Err(TokenRejection::WrongAudience);
        }
        if now >= claims.exp.saturating_add(LEEWAY_SECONDS) {
            return Err(TokenRejection::Expired);
        }
        if claims.iat > now.saturating_add(LEEWAY_SECONDS) {
            return Err(TokenRejection::NotYetValid);
        }
        if claims.exp.saturating_sub(claims.iat) > MAX_LIFETIME_SECONDS {
            return Err(TokenRejection::LifetimeTooLong);
        }
        if !claims
            .permissions
            .iter()
            .all(|permission| self.approved.contains(permission))
        {
            return Err(TokenRejection::PermissionNotApproved);
        }
        Ok(())
    }
}

fn decode_segment(segment: &str) -> Result<Vec<u8>, TokenRejection> {
    if segment.is_empty() {
        return Err(TokenRejection::Malformed);
    }
    URL_SAFE_NO_PAD
        .decode(segment)
        .map_err(|_| TokenRejection::Malformed)
}

pub fn sign_request_token(
    key: &Ed25519KeyPair,
    kid: &str,
    claims: &Claims,
) -> Result<String, serde_json::Error> {
    let header = serde_json::json!({ "alg": "EdDSA", "typ": "JWT", "kid": kid });
    let signing_input = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header)?),
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims)?)
    );
    let signature = URL_SAFE_NO_PAD.encode(key.sign(signing_input.as_bytes()));
    Ok(format!("{signing_input}.{signature}"))
}

pub fn public_jwk(key: &Ed25519KeyPair, kid: &str) -> Jwk {
    Jwk {
        kty: "OKP".to_owned(),
        crv: "Ed25519".to_owned(),
        x: URL_SAFE_NO_PAD.encode(key.public_key().as_ref()),
        kid: kid.to_owned(),
        alg: "EdDSA".to_owned(),
        usage: "sig".to_owned(),
    }
}

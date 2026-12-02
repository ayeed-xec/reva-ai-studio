use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::signature::{ED25519, Ed25519KeyPair, UnparsedPublicKey};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::host::Jwk;
use crate::token::TokenError;

const ALGORITHM: &str = "EdDSA";

pub(crate) struct SignedToken<'a> {
    signing_input: &'a str,
    header: Map<String, Value>,
    claims: Map<String, Value>,
    signature: Vec<u8>,
}

impl<'a> SignedToken<'a> {
    pub(crate) fn parse(token: &'a str) -> Result<Self, TokenError> {
        let mut segments = token.split('.');
        let (Some(header), Some(claims), Some(signature), None) = (
            segments.next(),
            segments.next(),
            segments.next(),
            segments.next(),
        ) else {
            return Err(TokenError::Malformed);
        };
        let signing_input = token
            .get(..header.len() + 1 + claims.len())
            .ok_or(TokenError::Malformed)?;
        Ok(Self {
            signing_input,
            header: json_object(header)?,
            claims: json_object(claims)?,
            signature: URL_SAFE_NO_PAD
                .decode(signature)
                .map_err(|_| TokenError::Malformed)?,
        })
    }

    pub(crate) fn key_id(&self) -> Result<&str, TokenError> {
        match self.header.get("alg").and_then(Value::as_str) {
            Some(ALGORITHM) => {}
            other => {
                return Err(TokenError::UnsupportedAlgorithm(
                    other.unwrap_or("no algorithm").to_owned(),
                ));
            }
        }
        self.header
            .get("kid")
            .and_then(Value::as_str)
            .filter(|kid| !kid.is_empty())
            .ok_or(TokenError::Malformed)
    }

    pub(crate) fn verify_signature(&self, key: &Jwk) -> Result<(), TokenError> {
        let public_key = URL_SAFE_NO_PAD
            .decode(&key.x)
            .map_err(|_| TokenError::BadSignature)?;
        UnparsedPublicKey::new(&ED25519, public_key)
            .verify(self.signing_input.as_bytes(), &self.signature)
            .map_err(|_| TokenError::BadSignature)
    }

    pub(crate) fn into_claims(self) -> Map<String, Value> {
        self.claims
    }
}

fn json_object(segment: &str) -> Result<Map<String, Value>, TokenError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(segment)
        .map_err(|_| TokenError::Malformed)?;
    serde_json::from_slice(&bytes).map_err(|_| TokenError::Malformed)
}

pub(crate) fn sign(
    key_pair: &Ed25519KeyPair,
    kid: &str,
    claims: &impl Serialize,
) -> Result<String, serde_json::Error> {
    let header = json!({ "alg": ALGORITHM, "typ": "JWT", "kid": kid });
    let signing_input = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header)?),
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims)?)
    );
    let signature = key_pair.sign(signing_input.as_bytes());
    Ok(format!(
        "{signing_input}.{}",
        URL_SAFE_NO_PAD.encode(signature.as_ref())
    ))
}

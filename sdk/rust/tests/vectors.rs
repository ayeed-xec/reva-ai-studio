use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::PathBuf;

use axum::http::{HeaderMap, HeaderName, HeaderValue};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use studio_extension::host::JwkSet;
use studio_extension::{DeliveryVerifier, Persona, RequestTokenVerifier};
use time::OffsetDateTime;

type TestResult = Result<(), Box<dyn Error>>;

#[derive(Deserialize)]
struct TokenVectors {
    issuer: String,
    audience: String,
    now: i64,
    jwks: JwkSet,
    cases: Vec<TokenCase>,
}

#[derive(Deserialize)]
struct TokenCase {
    name: String,
    token: String,
    reason: Option<String>,
    claims: Option<ExpectedClaims>,
}

#[derive(Deserialize)]
struct ExpectedClaims {
    sub: String,
    persona: Persona,
    permissions: Vec<String>,
    request_id: String,
}

#[derive(Deserialize)]
struct DeliveryVectors {
    secrets: Vec<String>,
    now: i64,
    cases: Vec<DeliveryCase>,
}

#[derive(Deserialize)]
struct DeliveryCase {
    name: String,
    headers: BTreeMap<String, String>,
    body: String,
    reason: Option<String>,
}

fn vectors<T: DeserializeOwned>(file: &str) -> Result<T, Box<dyn Error>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../spec/plugin-protocol/vectors")
        .join(file);
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

#[tokio::test]
async fn request_tokens_are_accepted_or_refused_for_the_reason_the_vectors_give() -> TestResult {
    let vectors: TokenVectors = vectors("request-tokens.json")?;
    let verifier =
        RequestTokenVerifier::with_keys(&vectors.issuer, &vectors.audience, vectors.jwks);
    let now = OffsetDateTime::from_unix_timestamp(vectors.now)?;
    for case in vectors.cases {
        let outcome = verifier.verify(&case.token, now).await;
        match (&case.reason, outcome, &case.claims) {
            (None, Ok(caller), Some(expected)) => {
                assert_eq!(caller.user_id, expected.sub, "{}", case.name);
                assert_eq!(caller.persona, expected.persona, "{}", case.name);
                assert_eq!(caller.permissions, expected.permissions, "{}", case.name);
                assert_eq!(caller.request_id, expected.request_id, "{}", case.name);
            }
            (Some(reason), Err(error), None) => {
                assert_eq!(error.reason(), reason, "{}", case.name);
            }
            (reason, outcome, _) => {
                return Err(format!("{}: expected {reason:?}, got {outcome:?}", case.name).into());
            }
        }
    }
    Ok(())
}

#[test]
fn deliveries_are_accepted_or_refused_for_the_reason_the_vectors_give() -> TestResult {
    let vectors: DeliveryVectors = vectors("deliveries.json")?;
    let verifier = DeliveryVerifier::new(&vectors.secrets);
    let now = OffsetDateTime::from_unix_timestamp(vectors.now)?;
    for case in vectors.cases {
        let mut headers = HeaderMap::new();
        for (name, value) in &case.headers {
            headers.insert(
                HeaderName::try_from(name.as_str())?,
                HeaderValue::try_from(value.as_str())?,
            );
        }
        let outcome = verifier.verify(&headers, case.body.as_bytes(), now);
        match (&case.reason, outcome) {
            (None, Ok(delivery)) => {
                assert_eq!(
                    Some(&delivery.id),
                    case.headers.get("studio-delivery-id"),
                    "{}",
                    case.name
                );
            }
            (Some(reason), Err(error)) => assert_eq!(error.reason(), reason, "{}", case.name),
            (reason, outcome) => {
                return Err(format!("{}: expected {reason:?}, got {outcome:?}", case.name).into());
            }
        }
    }
    Ok(())
}

#[test]
fn a_rotated_secret_is_accepted_from_the_space_separated_setting() -> TestResult {
    let vectors: DeliveryVectors = vectors("deliveries.json")?;
    let current = vectors.secrets.join(" ");
    let verifier = DeliveryVerifier::from_setting(&format!(
        "{current} vector-secret-retired-not-used-anywhere-else"
    ));
    let now = OffsetDateTime::from_unix_timestamp(vectors.now)?;
    let retired_only = vectors
        .cases
        .iter()
        .find(|case| case.name == "a delivery signed only with the retired secret")
        .ok_or("the vectors no longer hold the retired-secret case")?;
    let mut headers = HeaderMap::new();
    for (name, value) in &retired_only.headers {
        headers.insert(
            HeaderName::try_from(name.as_str())?,
            HeaderValue::try_from(value.as_str())?,
        );
    }

    assert!(
        verifier
            .verify(&headers, retired_only.body.as_bytes(), now)
            .is_ok()
    );
    Ok(())
}

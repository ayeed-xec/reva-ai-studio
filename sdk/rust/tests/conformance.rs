use std::error::Error;
use std::fs;

use ring::rand::SystemRandom;
use ring::signature::Ed25519KeyPair;
use serde::Deserialize;
use serde_json::{Value, json};
use studio_extension::token::{
    Claims, KeySet, Persona, SeenTokens, TokenRejection, TokenVerifier, public_jwk,
    sign_request_token,
};
use studio_extension::webhook::{
    SIGNATURE_HEADER, TIMESTAMP_HEADER, WebhookReceiver, WebhookRejection, webhook_signature,
};

type TestResult = Result<(), Box<dyn Error>>;

const SPEC: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../spec/plugin-protocol/v1/"
);

fn load<T: for<'de> Deserialize<'de>>(name: &str) -> Result<T, Box<dyn Error>> {
    Ok(serde_json::from_str(&fs::read_to_string(format!(
        "{SPEC}{name}"
    ))?)?)
}

#[derive(Deserialize)]
struct TokenSuite {
    jwks: KeySet,
    verifier: VerifierSettings,
    cases: Vec<TokenCase>,
}

#[derive(Deserialize)]
struct VerifierSettings {
    issuer: String,
    audience: String,
    approved_permissions: Vec<String>,
}

#[derive(Deserialize)]
struct TokenCase {
    name: String,
    now: i64,
    token: String,
    expect: Value,
}

#[derive(Deserialize)]
struct WebhookSuite {
    secret: String,
    cases: Vec<WebhookCase>,
}

#[derive(Deserialize)]
struct WebhookCase {
    name: String,
    now: i64,
    deliveries: Vec<Delivery>,
    expect: Vec<String>,
}

#[derive(Deserialize)]
struct Delivery {
    headers: Headers,
    body: String,
    signature: Option<String>,
}

#[derive(Deserialize)]
struct Headers {
    #[serde(rename = "Studio-Webhook-Timestamp")]
    timestamp: Option<String>,
    #[serde(rename = "Studio-Webhook-Signature")]
    signature: Option<String>,
}

#[test]
fn every_request_token_vector_gives_the_expected_result() -> TestResult {
    let suite: TokenSuite = load("conformance/request-tokens.json")?;
    let settings = suite.verifier;
    let verifier = TokenVerifier::new(
        settings.issuer,
        settings.audience,
        settings.approved_permissions,
        &suite.jwks,
    );
    for case in suite.cases {
        let result = match verifier.verify(&case.token, case.now) {
            Ok(context) => json!({
                "result": "valid",
                "context": {
                    "user_id": context.user_id,
                    "installation_id": context.installation_id,
                    "persona": context.persona,
                    "permissions": context.permissions,
                    "request_id": context.request_id,
                    "expires_at": context.expires_at,
                },
            }),
            Err(rejection) => json!({ "result": rejection.code() }),
        };
        assert_eq!(result["result"], case.expect["result"], "{}", case.name);
        if let Some(context) = case.expect.get("context") {
            assert_eq!(&result["context"], context, "{}", case.name);
        }
    }
    Ok(())
}

#[test]
fn tokens_this_sdk_signs_verify_with_its_published_key() -> TestResult {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map_err(|_| "could not generate a key")?;
    let key = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|_| "could not read the key")?;
    let now = 1_798_761_600;
    let key_set = KeySet {
        keys: vec![public_jwk(&key, "k1")],
    };
    let verifier = TokenVerifier::new("https://studio.test", "hello", ["shell.navigate"], &key_set);
    let claims = Claims {
        iss: "https://studio.test".to_owned(),
        aud: "hello".to_owned(),
        sub: "u1".to_owned(),
        installation_id: "i1".to_owned(),
        persona: Persona::Faculty,
        permissions: vec!["shell.navigate".to_owned()],
        jti: "r1".to_owned(),
        iat: now,
        exp: now + 60,
    };
    let context = verifier.verify(&sign_request_token(&key, "k1", &claims)?, now)?;
    assert_eq!(context.persona, Persona::Faculty);
    Ok(())
}

#[test]
fn a_request_token_is_accepted_once_until_it_expires() -> TestResult {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map_err(|_| "could not generate a key")?;
    let key = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|_| "could not read the key")?;
    let now = 1_798_761_600;
    let key_set = KeySet {
        keys: vec![public_jwk(&key, "k1")],
    };
    let verifier = TokenVerifier::new("https://studio.test", "hello", ["shell.navigate"], &key_set);
    let token = sign_request_token(
        &key,
        "k1",
        &Claims {
            iss: "https://studio.test".to_owned(),
            aud: "hello".to_owned(),
            sub: "u1".to_owned(),
            installation_id: "i1".to_owned(),
            persona: Persona::Faculty,
            permissions: vec!["shell.navigate".to_owned()],
            jti: "r1".to_owned(),
            iat: now,
            exp: now + 60,
        },
    )?;
    let seen = SeenTokens::new();

    let first = verifier.verify(&token, now)?;
    seen.claim(&first, now)?;
    let again = verifier.verify(&token, now + 30)?;

    assert_eq!(seen.claim(&again, now + 30), Err(TokenRejection::Replayed));
    assert_eq!(TokenRejection::Replayed.code(), "replayed");
    Ok(())
}

#[test]
fn a_delivery_in_flight_is_not_accepted_twice_and_is_accepted_again_once_released() -> TestResult {
    let secret = "whsec_fixture";
    let now = 1_798_761_600;
    let body = json!({
        "id": "d1",
        "type": "labs.published",
        "occurred_at": "2026-12-01T00:00:00Z",
        "installation_id": "i1",
        "data": {}
    })
    .to_string();
    let signature = webhook_signature(secret, now, body.as_bytes());
    let timestamp = now.to_string();
    let receiver = WebhookReceiver::new(secret);
    let deliver = || {
        receiver.verify(
            Some(timestamp.as_str()),
            Some(signature.as_str()),
            body.as_bytes(),
            now,
        )
    };

    let first = deliver()?;
    assert_eq!(deliver(), Err(WebhookRejection::Replayed));
    receiver.release(&first);
    let retried = deliver()?;
    receiver.mark_handled(&retried);
    assert_eq!(deliver(), Err(WebhookRejection::Replayed));
    assert!(!TIMESTAMP_HEADER.is_empty() && !SIGNATURE_HEADER.is_empty());
    Ok(())
}

#[test]
fn every_webhook_vector_gives_the_expected_results() -> TestResult {
    let suite: WebhookSuite = load("conformance/webhooks.json")?;
    for case in suite.cases {
        let receiver = WebhookReceiver::new(&suite.secret);
        let results: Vec<String> = case
            .deliveries
            .iter()
            .map(|delivery| {
                match receiver.verify(
                    delivery.headers.timestamp.as_deref(),
                    delivery.headers.signature.as_deref(),
                    delivery.body.as_bytes(),
                    case.now,
                ) {
                    Ok(accepted) => {
                        receiver.mark_handled(&accepted);
                        "valid".to_owned()
                    }
                    Err(rejection) => rejection.code().to_owned(),
                }
            })
            .collect();
        assert_eq!(results, case.expect, "{}", case.name);
    }
    Ok(())
}

#[test]
fn signer_produces_the_published_signature() -> TestResult {
    let suite: WebhookSuite = load("conformance/webhooks.json")?;
    let signed: Vec<&Delivery> = suite
        .cases
        .iter()
        .flat_map(|case| &case.deliveries)
        .filter(|delivery| delivery.signature.is_some())
        .collect();
    assert_ne!(signed.len(), 0);
    for delivery in signed {
        let timestamp: i64 = delivery
            .headers
            .timestamp
            .as_deref()
            .unwrap_or_default()
            .parse()?;
        let signature = webhook_signature(&suite.secret, timestamp, delivery.body.as_bytes());
        assert_eq!(Some(signature), delivery.signature);
    }
    Ok(())
}

#[test]
fn openapi_operations_are_the_ones_the_client_implements() -> TestResult {
    let document: Value = load("openapi.json")?;
    let mut operations: Vec<&str> = document["paths"]
        .as_object()
        .into_iter()
        .flat_map(|paths| paths.values())
        .filter_map(Value::as_object)
        .flat_map(|item| item.values())
        .filter_map(|operation| operation.get("operationId").and_then(Value::as_str))
        .collect();
    operations.sort_unstable();
    assert_eq!(
        operations,
        [
            "deleteValue",
            "getHealth",
            "getSigningKeys",
            "getUser",
            "getValue",
            "publishEvent",
            "putValue"
        ]
    );
    Ok(())
}

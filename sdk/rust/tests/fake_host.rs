use std::error::Error;

use serde_json::{Map, json};
use studio_extension::{
    Approval, Caller, DeliveryVerifier, FakeHost, HostClient, Persona, RequestTokenVerifier,
    Settings, SettingsError, TokenError,
};
use time::{Duration, OffsetDateTime};

type TestResult = Result<(), Box<dyn Error>>;

async fn started() -> Result<(FakeHost, RequestTokenVerifier), Box<dyn Error>> {
    let host = FakeHost::start(Approval {
        extension_id: "lab-feedback".to_owned(),
        version: "1.0.0".to_owned(),
        host_permissions: Vec::new(),
        callbacks: Vec::new(),
    })
    .await?;
    let verifier = RequestTokenVerifier::new(
        HostClient::new(host.url(), host.installation_token())?,
        "lab-feedback",
    );
    Ok((host, verifier))
}

fn faculty() -> Caller {
    Caller {
        user_id: "6f1d3c2a-8b4e-4f5a-9c7d-2e1b0a9f8e7d".to_owned(),
        persona: Persona::Faculty,
        permissions: vec!["lab-feedback.view".to_owned()],
        request_id: "01JE8Q4V2N7Z5W3X9K6M1P0RTA".to_owned(),
    }
}

#[tokio::test]
async fn a_minted_request_token_verifies_as_the_same_caller() -> TestResult {
    let (host, verifier) = started().await?;
    let now = OffsetDateTime::now_utc();

    let caller = verifier
        .verify(&host.request_token(&faculty(), now)?, now)
        .await?;

    assert_eq!(caller, faculty());
    assert!(caller.holds("lab-feedback.view"));
    assert!(!caller.holds("lab-feedback.manage"));
    Ok(())
}

#[tokio::test]
async fn refetches_the_key_set_for_an_unknown_key_at_most_every_30_seconds() -> TestResult {
    let (host, verifier) = started().await?;
    let start = OffsetDateTime::now_utc();
    verifier
        .verify(&host.request_token(&faculty(), start)?, start)
        .await?;
    host.rotate_key()?;
    let soon = start + Duration::seconds(5);
    let later = start + Duration::seconds(31);

    let refused = verifier
        .verify(&host.request_token(&faculty(), soon)?, soon)
        .await;
    let fetches_after_refusal = host.key_set_requests();
    let accepted = verifier
        .verify(&host.request_token(&faculty(), later)?, later)
        .await;

    assert!(matches!(refused, Err(TokenError::UnknownKey(_))));
    assert_eq!(fetches_after_refusal, 1);
    assert_eq!(accepted?, faculty());
    assert_eq!(host.key_set_requests(), 2);
    Ok(())
}

#[tokio::test]
async fn a_signed_delivery_verifies_with_the_webhook_secret() -> TestResult {
    let (host, _verifier) = started().await?;
    let now = OffsetDateTime::now_utc();
    let mut data = Map::new();
    data.insert(
        "lab_id".to_owned(),
        json!("2b7e4c1a-5d3f-4e8b-9a6c-1f0e2d3c4b5a"),
    );

    let signed = host.delivery("labs.lab_published", &data, now)?;
    let delivery = DeliveryVerifier::from_setting(host.webhook_secret()).verify(
        &signed.headers,
        &signed.body,
        now,
    )?;

    assert_eq!(delivery.event_type, "labs.lab_published");
    assert_eq!(delivery.data, data);
    Ok(())
}

#[test]
fn settings_name_the_variable_that_is_missing() {
    let outcome = Settings::from_lookup(|name| (name == "PORT").then(|| "8000".to_owned()));

    assert!(matches!(
        outcome,
        Err(SettingsError::Missing("STUDIO_HOST_URL"))
    ));
}

#[test]
fn settings_refuse_a_port_that_is_not_a_number() {
    let outcome = Settings::from_lookup(|name| {
        Some(if name == "PORT" { "eighty" } else { "set" }.to_owned())
    });

    assert!(matches!(outcome, Err(SettingsError::InvalidPort(port)) if port == "eighty"));
}

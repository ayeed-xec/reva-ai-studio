use studio_auth::config::IssuerUrl;
use studio_auth::groups::GroupClaim;
use studio_auth::oidc::id_token::{IdTokenError, IdTokenVerifier};

use crate::support::{
    CLIENT_ID, FIXTURE_ISSUER, FIXTURE_NONCE, TestResult, fixture_time, id_tokens, published_keys,
};

fn verifier() -> TestResult<IdTokenVerifier> {
    Ok(IdTokenVerifier::new(
        IssuerUrl::try_from(FIXTURE_ISSUER.to_owned())?,
        CLIENT_ID.to_owned(),
        published_keys()?,
    ))
}

fn rejection(token: &str, nonce: &str, seconds_after_issue: i64) -> TestResult<IdTokenError> {
    match verifier()?.verify(token, nonce, fixture_time(seconds_after_issue)?) {
        Ok(identity) => Err(format!("token was accepted as {identity:?}").into()),
        Err(error) => Ok(error),
    }
}

#[test]
fn accepts_the_recorded_token_and_reads_the_identity() -> TestResult {
    let identity = verifier()?.verify(&id_tokens()?.valid, FIXTURE_NONCE, fixture_time(60)?)?;

    assert_eq!(identity.subject, "fixture-subject-1");
    assert_eq!(identity.display_name, "Fixture Student");
    assert_eq!(
        identity.email.as_deref(),
        Some("fixture.student@example.org")
    );
    assert_eq!(
        identity.groups,
        GroupClaim::Listed(vec![
            "fixture-group-students".to_owned(),
            "fixture-group-unrelated".to_owned()
        ])
    );
    Ok(())
}

#[test]
fn refuses_a_token_issued_for_another_application() -> TestResult {
    let error = rejection(&id_tokens()?.other_audience, FIXTURE_NONCE, 60)?;

    assert_eq!(error, IdTokenError::WrongAudience);
    Ok(())
}

#[test]
fn refuses_a_token_from_another_issuer() -> TestResult {
    let error = rejection(&id_tokens()?.other_issuer, FIXTURE_NONCE, 60)?;

    assert_eq!(error, IdTokenError::WrongIssuer);
    Ok(())
}

#[test]
fn refuses_a_token_signed_by_a_key_the_provider_does_not_hold() -> TestResult {
    let error = rejection(&id_tokens()?.forged_signature, FIXTURE_NONCE, 60)?;

    assert_eq!(error, IdTokenError::BadSignature);
    Ok(())
}

#[test]
fn refuses_a_token_whose_payload_was_altered() -> TestResult {
    let token = id_tokens()?.valid;
    let mut parts: Vec<&str> = token.split('.').collect();
    let other = id_tokens()?.other_audience;
    let other_payload = other.split('.').nth(1).ok_or("fixture has no payload")?;
    *parts.get_mut(1).ok_or("fixture has no payload")? = other_payload;

    let error = rejection(&parts.join("."), FIXTURE_NONCE, 60)?;

    assert_eq!(error, IdTokenError::BadSignature);
    Ok(())
}

#[test]
fn refuses_a_token_signed_with_a_shared_secret_algorithm() -> TestResult {
    let error = rejection(&id_tokens()?.symmetric_algorithm, FIXTURE_NONCE, 60)?;

    assert!(matches!(error, IdTokenError::UnsupportedAlgorithm(_)));
    Ok(())
}

#[test]
fn reports_a_token_signed_with_an_unpublished_key() -> TestResult {
    let error = rejection(&id_tokens()?.unknown_key, FIXTURE_NONCE, 60)?;

    assert_eq!(error, IdTokenError::UnknownKey("rotated-key".to_owned()));
    Ok(())
}

#[test]
fn refuses_a_token_for_a_different_sign_in() -> TestResult {
    let error = rejection(&id_tokens()?.valid, "another-nonce", 60)?;

    assert_eq!(error, IdTokenError::NonceMismatch);
    Ok(())
}

#[test]
fn accepts_a_token_within_five_minutes_of_clock_skew() -> TestResult {
    let tokens = id_tokens()?;

    verifier()?.verify(&tokens.valid, FIXTURE_NONCE, fixture_time(-300)?)?;
    verifier()?.verify(&tokens.valid, FIXTURE_NONCE, fixture_time(3600 + 300)?)?;
    Ok(())
}

#[test]
fn refuses_an_expired_token() -> TestResult {
    let error = rejection(&id_tokens()?.valid, FIXTURE_NONCE, 3600 + 301)?;

    assert_eq!(error, IdTokenError::Expired);
    Ok(())
}

#[test]
fn refuses_a_token_that_is_not_valid_yet() -> TestResult {
    let error = rejection(&id_tokens()?.valid, FIXTURE_NONCE, -301)?;

    assert_eq!(error, IdTokenError::NotYetValid);
    Ok(())
}

#[test]
fn refuses_a_token_without_a_display_name() -> TestResult {
    let error = rejection(&id_tokens()?.without_name, FIXTURE_NONCE, 60)?;

    assert_eq!(error, IdTokenError::MissingName);
    Ok(())
}

#[test]
fn refuses_text_that_is_not_a_token() -> TestResult {
    let error = rejection("not-a-token", FIXTURE_NONCE, 60)?;

    assert_eq!(error, IdTokenError::Malformed);
    Ok(())
}

#[test]
fn reports_group_overage_instead_of_an_empty_group_list() -> TestResult {
    let identity = verifier()?.verify(
        &id_tokens()?.group_overage,
        FIXTURE_NONCE,
        fixture_time(60)?,
    )?;

    assert_eq!(identity.groups, GroupClaim::TooManyToList);
    Ok(())
}

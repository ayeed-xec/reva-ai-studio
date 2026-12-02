use reqwest::StatusCode;
use studio_auth::oidc::id_token::IdTokenError;
use studio_auth::oidc::{AuthorizationRequest, CALLBACK_PATH, OidcClient, OidcError};
use studio_auth::pkce::PkceVerifier;
use url::Url;

use crate::support::provider::{FakeProvider, REJECTED_CODE, http_client};
use crate::support::{
    CLIENT_ID, FIXTURE_NONCE, STUDENT_GROUPS, TestResult, fixture_time, id_tokens, oidc_config,
};

const PUBLIC_URL: &str = "https://studio.example.org";

async fn discover(provider: &FakeProvider) -> TestResult<Result<OidcClient, OidcError>> {
    let config = oidc_config(&provider.issuer, STUDENT_GROUPS)?;
    Ok(OidcClient::discover(&config, &Url::parse(PUBLIC_URL)?, http_client()?).await)
}

#[tokio::test]
async fn builds_an_authorization_url_with_an_s256_pkce_challenge() -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    let client = discover(&provider).await??;
    let verifier = PkceVerifier::generate()?;

    let url = client.authorization_url(&AuthorizationRequest {
        state: "fixture-state",
        nonce: FIXTURE_NONCE,
        verifier: &verifier,
    });

    assert_eq!(
        url.as_str().split('?').next(),
        Some(format!("{}/authorize", provider.base).as_str())
    );
    let query: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    let expected = [
        ("client_id", CLIENT_ID.to_owned()),
        ("response_type", "code".to_owned()),
        ("redirect_uri", format!("{PUBLIC_URL}{CALLBACK_PATH}")),
        ("scope", "openid profile email".to_owned()),
        ("state", "fixture-state".to_owned()),
        ("nonce", FIXTURE_NONCE.to_owned()),
        ("code_challenge", verifier.challenge()),
        ("code_challenge_method", "S256".to_owned()),
    ];
    for (name, value) in expected {
        assert!(
            query.contains(&(name.to_owned(), value.clone())),
            "{name}={value} missing from {url}"
        );
    }
    assert!(!query.iter().any(|(_, value)| value == verifier.as_str()));
    Ok(())
}

#[tokio::test]
async fn exchanges_the_code_with_the_pkce_verifier_and_client_secret() -> TestResult {
    let tokens = id_tokens()?;
    let provider = FakeProvider::start(tokens.valid.clone()).await?;
    let client = discover(&provider).await??;
    let verifier = PkceVerifier::generate()?;

    let id_token = client.exchange_code("fixture-code", &verifier).await?;

    assert_eq!(id_token, tokens.valid);
    let requests = provider.token_requests().await;
    let form = requests
        .first()
        .ok_or("no token request reached the provider")?;
    let field = |name: &str| form.get(name).map(String::as_str);
    assert_eq!(field("grant_type"), Some("authorization_code"));
    assert_eq!(field("code"), Some("fixture-code"));
    assert_eq!(field("code_verifier"), Some(verifier.as_str()));
    assert_eq!(field("client_id"), Some(CLIENT_ID));
    assert_eq!(field("client_secret"), Some("fixture-client-secret"));
    assert_eq!(
        field("redirect_uri"),
        Some(format!("{PUBLIC_URL}{CALLBACK_PATH}").as_str())
    );
    Ok(())
}

#[tokio::test]
async fn reports_a_code_the_provider_refuses() -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    let client = discover(&provider).await??;

    let error = client
        .exchange_code(REJECTED_CODE, &PkceVerifier::generate()?)
        .await
        .err();

    assert!(matches!(
        error,
        Some(OidcError::CodeRefused { status: StatusCode::BAD_REQUEST, ref error }) if error == "invalid_grant"
    ));
    Ok(())
}

#[tokio::test]
async fn refuses_a_provider_that_publishes_a_different_issuer() -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    provider
        .publish_issuer("https://login.example.org/another-tenant/v2.0")
        .await;

    let error = discover(&provider).await?.err();

    assert!(matches!(error, Some(OidcError::IssuerMismatch { .. })));
    Ok(())
}

#[tokio::test]
async fn fetches_the_published_keys_again_when_a_token_names_an_unknown_key() -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    let client = discover(&provider).await??;

    let error = client
        .verify(&id_tokens()?.unknown_key, FIXTURE_NONCE, fixture_time(60)?)
        .await
        .err();

    assert!(matches!(
        error,
        Some(OidcError::IdToken(IdTokenError::UnknownKey(_)))
    ));
    assert_eq!(provider.key_fetches(), 2);
    Ok(())
}

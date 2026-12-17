use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use sqlx::PgPool;
use studio_auth::groups::Admission;
use studio_auth::http::{AuthState, OIDC_START_PATH, SignInMethod};
use studio_auth::oidc::{CALLBACK_PATH, OidcClient};
use studio_auth::service::OidcSignIn;
use studio_auth::session::SIGN_IN_COOKIE;
use tower::ServiceExt;
use url::Url;

use crate::support::provider::{FakeProvider, http_client};
use crate::support::{
    STUDENT_GROUPS, TestResult, accept_any_email, auth_app, id_tokens, oidc_config,
};

struct SignInStarted {
    cookie: String,
    state: String,
}

async fn oidc_app(pool: PgPool, provider: &FakeProvider) -> TestResult<Router> {
    accept_any_email(&pool).await?;
    let config = oidc_config(&provider.issuer, STUDENT_GROUPS)?;
    let client = OidcClient::discover(
        &config,
        &Url::parse("https://studio.example.org")?,
        http_client()?,
    )
    .await?;
    let sign_in = OidcSignIn {
        client,
        admission: Admission::new(config.groups, config.access_contact),
    };
    Ok(auth_app(AuthState::new(
        pool,
        SignInMethod::Oidc(Arc::new(sign_in)),
    )))
}

async fn send(app: &Router, request: Request<Body>) -> TestResult<Response> {
    Ok(app.clone().oneshot(request).await?)
}

async fn start(app: &Router) -> TestResult<SignInStarted> {
    let response = send(app, Request::get(OIDC_START_PATH).body(Body::empty())?).await?;
    let location = Url::parse(
        response
            .headers()
            .get(header::LOCATION)
            .ok_or("no redirect")?
            .to_str()?,
    )?;
    let state = location
        .query_pairs()
        .find(|(name, _)| name == "state")
        .map(|(_, value)| value.into_owned())
        .ok_or("no state in the authorization URL")?;
    let cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .ok_or("no sign-in cookie")?
        .to_str()?
        .split(';')
        .next()
        .ok_or("empty cookie")?
        .to_owned();
    Ok(SignInStarted { cookie, state })
}

fn callback(cookie: &str, state: &str) -> TestResult<Request<Body>> {
    Ok(
        Request::get(format!("{CALLBACK_PATH}?code=fixture-code&state={state}"))
            .header(header::COOKIE, cookie)
            .body(Body::empty())?,
    )
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn start_redirects_to_the_provider_and_binds_the_browser(pool: PgPool) -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    let app = oidc_app(pool, &provider).await?;

    let response = send(&app, Request::get(OIDC_START_PATH).body(Body::empty())?).await?;

    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let location = response
        .headers()
        .get(header::LOCATION)
        .ok_or("no redirect")?
        .to_str()?;
    assert!(location.starts_with(&format!("{}/authorize?", provider.base)));
    let set_cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .ok_or("no sign-in cookie")?
        .to_str()?;
    assert!(set_cookie.starts_with(&format!("{SIGN_IN_COOKIE}=")));
    for attribute in ["HttpOnly", "Secure", "SameSite=Lax", "Path=/"] {
        assert!(
            set_cookie.contains(attribute),
            "{attribute} missing from {set_cookie}"
        );
    }
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn refuses_a_callback_for_a_sign_in_another_browser_started(pool: PgPool) -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    let app = oidc_app(pool, &provider).await?;
    let ours = start(&app).await?;
    let theirs = start(&app).await?;

    let response = send(&app, callback(&ours.cookie, &theirs.state)?).await?;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(provider.token_requests().await.len(), 0);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_sign_in_can_be_completed_only_once(pool: PgPool) -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    let app = oidc_app(pool, &provider).await?;
    let started = start(&app).await?;
    send(&app, callback(&started.cookie, &started.state)?).await?;

    let replay = send(&app, callback(&started.cookie, &started.state)?).await?;

    assert_eq!(replay.status(), StatusCode::BAD_REQUEST);
    assert_eq!(provider.token_requests().await.len(), 1);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn verifies_the_id_token_before_starting_a_session(pool: PgPool) -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    let app = oidc_app(pool, &provider).await?;
    let started = start(&app).await?;

    let response = send(&app, callback(&started.cookie, &started.state)?).await?;

    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    assert!(response.headers().get(header::SET_COOKIE).is_none());
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn reports_a_sign_in_the_provider_declined(pool: PgPool) -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    let app = oidc_app(pool, &provider).await?;
    let started = start(&app).await?;

    let response = send(
        &app,
        Request::get(format!(
            "{CALLBACK_PATH}?error=access_denied&state={}",
            started.state
        ))
        .header(header::COOKIE, &started.cookie)
        .body(Body::empty())?,
    )
    .await?;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    Ok(())
}

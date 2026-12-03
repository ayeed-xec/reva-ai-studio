use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use serde_json::json;
use sqlx::PgPool;
use studio_auth::groups::Admission;
use studio_auth::http::{AuthState, LOCAL_SIGN_IN_PATH, OIDC_START_PATH, SignInMethod};
use studio_auth::local::NewLocalAccount;
use studio_auth::oidc::{CALLBACK_PATH, OidcClient};
use studio_auth::persona::Persona;
use studio_auth::secret::SecretString;
use studio_auth::service::{self, OidcSignIn};
use studio_auth::trial::{TRIAL_PATH, TrialOutcome};
use studio_auth::user::UserId;
use time::OffsetDateTime;
use tower::ServiceExt;
use url::Url;

use crate::support::provider::{FakeProvider, http_client};
use crate::support::{STUDENT_GROUPS, TestResult, auth_app, id_tokens, oidc_config};

const PASSWORD: &str = "fixture password for switching";
const EMERGENCY: &str = "fixture.emergency";

async fn account(pool: &PgPool, username: &str, persona: Persona) -> TestResult<UserId> {
    Ok(service::create_local_account(
        pool,
        NewLocalAccount {
            username: username.to_owned(),
            password: SecretString::new(PASSWORD),
            display_name: username.to_owned(),
            persona,
        },
        OffsetDateTime::now_utc(),
    )
    .await?)
}

async fn single_sign_on(provider: &FakeProvider) -> TestResult<Arc<OidcSignIn>> {
    let config = oidc_config(&provider.issuer, STUDENT_GROUPS)?;
    let client = OidcClient::discover(
        &config,
        &Url::parse("https://studio.example.org")?,
        http_client()?,
    )
    .await?;
    Ok(Arc::new(OidcSignIn {
        client,
        admission: Admission::new(None, config.access_contact),
    }))
}

async fn send(app: &Router, request: Request<Body>) -> TestResult<Response> {
    Ok(app.clone().oneshot(request).await?)
}

async fn local_sign_in(app: &Router, username: &str) -> TestResult<Response> {
    send(
        app,
        Request::post(LOCAL_SIGN_IN_PATH)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(
                &json!({ "username": username, "password": PASSWORD }),
            )?))?,
    )
    .await
}

fn first_cookie(response: &Response) -> TestResult<String> {
    Ok(response
        .headers()
        .get(header::SET_COOKIE)
        .ok_or("no cookie was set")?
        .to_str()?
        .split(';')
        .next()
        .ok_or("empty cookie")?
        .to_owned())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn turning_on_single_sign_on_takes_effect_without_a_restart(pool: PgPool) -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    let auth = AuthState::new(pool, SignInMethod::Local);
    let app = auth_app(auth.clone());
    let before = send(&app, Request::get(OIDC_START_PATH).body(Body::empty())?).await?;

    auth.switch_to(SignInMethod::Oidc(single_sign_on(&provider).await?));
    let after = send(&app, Request::get(OIDC_START_PATH).body(Body::empty())?).await?;

    assert_eq!(before.status(), StatusCode::BAD_REQUEST);
    assert_eq!(after.status(), StatusCode::SEE_OTHER);
    let location = after
        .headers()
        .get(header::LOCATION)
        .ok_or("no redirect")?
        .to_str()?;
    assert!(location.starts_with(&format!("{}/authorize?", provider.base)));
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn the_emergency_administrator_signs_in_while_single_sign_on_is_on(
    pool: PgPool,
) -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    account(&pool, EMERGENCY, Persona::Admin).await?;
    account(&pool, "fixture.faculty", Persona::Faculty).await?;
    let auth = AuthState::new(pool, SignInMethod::Oidc(single_sign_on(&provider).await?))
        .with_emergency_admin(EMERGENCY);
    let app = auth_app(auth);

    let emergency = local_sign_in(&app, EMERGENCY).await?;
    let faculty = local_sign_in(&app, "fixture.faculty").await?;

    assert_eq!(emergency.status(), StatusCode::NO_CONTENT);
    assert_eq!(faculty.status(), StatusCode::UNAUTHORIZED);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_failed_test_sign_in_is_recorded_without_a_session_or_a_switch(
    pool: PgPool,
) -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    let admin = account(&pool, EMERGENCY, Persona::Admin).await?;
    let auth = AuthState::new(pool, SignInMethod::Local).with_emergency_admin(EMERGENCY);
    let app = auth_app(auth.clone());
    let session = first_cookie(&local_sign_in(&app, EMERGENCY).await?)?;
    auth.prepare_trial(
        single_sign_on(&provider).await?,
        "draft-1".to_owned(),
        admin,
    );

    let started = send(
        &app,
        Request::get(TRIAL_PATH)
            .header(header::COOKIE, &session)
            .body(Body::empty())?,
    )
    .await?;
    let state = Url::parse(
        started
            .headers()
            .get(header::LOCATION)
            .ok_or("no redirect")?
            .to_str()?,
    )?
    .query_pairs()
    .find(|(name, _)| name == "state")
    .map(|(_, value)| value.into_owned())
    .ok_or("no state")?;
    let cookies = format!("{session}; {}", first_cookie(&started)?);
    let finished = send(
        &app,
        Request::get(format!("{CALLBACK_PATH}?error=access_denied&state={state}"))
            .header(header::COOKIE, cookies)
            .body(Body::empty())?,
    )
    .await?;

    assert_eq!(
        finished
            .headers()
            .get(header::LOCATION)
            .map(|location| location.to_str().unwrap_or_default()),
        Some("/admin/settings/sign-in")
    );
    let outcome = auth
        .trial_status()
        .and_then(|trial| trial.outcome)
        .ok_or("the test outcome was not recorded")?;
    assert!(
        matches!(outcome, TrialOutcome::Failed { ref reason, .. } if reason.contains("access_denied"))
    );
    assert!(auth.passed_trial("draft-1").is_none());
    assert!(matches!(auth.method(), SignInMethod::Local));
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn only_the_administrator_who_asked_for_the_test_can_start_it(pool: PgPool) -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    let admin = account(&pool, EMERGENCY, Persona::Admin).await?;
    account(&pool, "fixture.other", Persona::Admin).await?;
    let auth = AuthState::new(pool, SignInMethod::Local);
    let app = auth_app(auth.clone());
    let other = first_cookie(&local_sign_in(&app, "fixture.other").await?)?;
    auth.prepare_trial(
        single_sign_on(&provider).await?,
        "draft-1".to_owned(),
        admin,
    );

    let started = send(
        &app,
        Request::get(TRIAL_PATH)
            .header(header::COOKIE, other)
            .body(Body::empty())?,
    )
    .await?;

    assert_eq!(started.status(), StatusCode::BAD_REQUEST);
    Ok(())
}

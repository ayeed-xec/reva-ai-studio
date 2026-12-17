use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use serde_json::json;
use sqlx::PgPool;
use studio_auth::audit::{EMERGENCY_SIGN_IN, TRIAL_FAILED};
use studio_auth::groups::Admission;
use studio_auth::http::{
    AuthState, LOCAL_SIGN_IN_PATH, OIDC_START_PATH, SIGN_IN_METHOD_PATH, SignInMethod,
};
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
async fn accounts_named_in_the_settings_keep_their_password_while_single_sign_on_is_on(
    pool: PgPool,
) -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    account(&pool, "fixture.admin", Persona::Admin).await?;
    account(&pool, "fixture.faculty", Persona::Faculty).await?;
    let auth = AuthState::new(pool, SignInMethod::Oidc(single_sign_on(&provider).await?))
        .with_emergency_admin(EMERGENCY)
        .also_admitting(&["fixture.admin".to_owned()]);
    let app = auth_app(auth);

    let admin = local_sign_in(&app, "fixture.admin").await?;
    let faculty = local_sign_in(&app, "fixture.faculty").await?;

    assert_eq!(admin.status(), StatusCode::NO_CONTENT);
    assert_eq!(faculty.status(), StatusCode::UNAUTHORIZED);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_refused_sign_in_shows_a_page_that_escapes_what_the_provider_said(
    pool: PgPool,
) -> TestResult {
    let app = auth_app(AuthState::new(pool, SignInMethod::Local));

    let response = send(
        &app,
        Request::get(format!("{CALLBACK_PATH}?error=%3Cscript%3Ex")).body(Body::empty())?,
    )
    .await?;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let page = String::from_utf8(to_bytes(response.into_body(), 10_000).await?.to_vec())?;
    assert!(page.contains("Go back to sign in"));
    assert!(page.contains("&lt;script&gt;x"));
    assert!(!page.contains("<script>"));
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_failed_test_sign_in_is_recorded_without_a_session_or_a_switch(
    pool: PgPool,
) -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    let admin = account(&pool, EMERGENCY, Persona::Admin).await?;
    let auth = AuthState::new(pool.clone(), SignInMethod::Local).with_emergency_admin(EMERGENCY);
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
    assert_eq!(
        audited(&pool, TRIAL_FAILED).await?,
        [(Some(admin.as_uuid()), Some(401))]
    );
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

fn local_sign_in_from(username: &str, password: &str, address: &str) -> TestResult<Request<Body>> {
    Ok(Request::post(LOCAL_SIGN_IN_PATH)
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-real-ip", address)
        .body(Body::from(serde_json::to_vec(
            &json!({ "username": username, "password": password }),
        )?))?)
}

async fn audited(pool: &PgPool, path: &str) -> TestResult<Vec<(Option<uuid::Uuid>, Option<i16>)>> {
    Ok(
        sqlx::query_as("SELECT actor_id, status FROM audit_events WHERE path = $1")
            .bind(path)
            .fetch_all(pool)
            .await?,
    )
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn when_single_sign_on_failed_to_start_only_the_emergency_administrator_signs_in(
    pool: PgPool,
) -> TestResult {
    let emergency = account(&pool, EMERGENCY, Persona::Admin).await?;
    account(&pool, "fixture.pilot", Persona::Admin).await?;
    let auth =
        AuthState::new(pool.clone(), SignInMethod::EmergencyOnly).with_emergency_admin(EMERGENCY);
    let app = auth_app(auth);

    let pilot = local_sign_in(&app, "fixture.pilot").await?;
    let administrator = local_sign_in(&app, EMERGENCY).await?;
    let method = send(&app, Request::get(SIGN_IN_METHOD_PATH).body(Body::empty())?).await?;

    assert_eq!(pilot.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(administrator.status(), StatusCode::NO_CONTENT);
    let method: serde_json::Value =
        serde_json::from_slice(&to_bytes(method.into_body(), usize::MAX).await?)?;
    assert_eq!(method["method"], "emergency_only");
    assert_eq!(method["emergency"], true);
    assert_eq!(
        audited(&pool, EMERGENCY_SIGN_IN).await?,
        [(Some(emergency.as_uuid()), Some(204))]
    );
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_local_sign_in_with_single_sign_on_off_is_not_an_emergency(pool: PgPool) -> TestResult {
    account(&pool, EMERGENCY, Persona::Admin).await?;
    let auth = AuthState::new(pool.clone(), SignInMethod::Local).with_emergency_admin(EMERGENCY);

    let signed_in = local_sign_in(&auth_app(auth), EMERGENCY).await?;

    assert_eq!(signed_in.status(), StatusCode::NO_CONTENT);
    assert_eq!(audited(&pool, EMERGENCY_SIGN_IN).await?, Vec::new());
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn wrong_passwords_from_one_address_do_not_lock_the_emergency_administrator_out_elsewhere(
    pool: PgPool,
) -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    account(&pool, EMERGENCY, Persona::Admin).await?;
    let auth = AuthState::new(pool, SignInMethod::Oidc(single_sign_on(&provider).await?))
        .with_emergency_admin(EMERGENCY);
    let app = auth_app(auth);
    for _ in 0..5 {
        let wrong = send(
            &app,
            local_sign_in_from(EMERGENCY, "not the password at all", "203.0.113.7")?,
        )
        .await?;
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    }

    let attacker = send(
        &app,
        local_sign_in_from(EMERGENCY, PASSWORD, "203.0.113.7")?,
    )
    .await?;
    let operator = send(
        &app,
        local_sign_in_from(EMERGENCY, PASSWORD, "198.51.100.4")?,
    )
    .await?;

    assert_eq!(attacker.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(operator.status(), StatusCode::NO_CONTENT);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_username_single_sign_on_refuses_takes_as_long_as_a_wrong_password(
    pool: PgPool,
) -> TestResult {
    let provider = FakeProvider::start(id_tokens()?.valid).await?;
    account(&pool, EMERGENCY, Persona::Admin).await?;
    let auth = AuthState::new(pool, SignInMethod::Oidc(single_sign_on(&provider).await?))
        .with_emergency_admin(EMERGENCY);
    let app = auth_app(auth);

    let started = std::time::Instant::now();
    let wrong = send(
        &app,
        local_sign_in_from(EMERGENCY, "not the password at all", "203.0.113.7")?,
    )
    .await?;
    let checked = started.elapsed();
    let started = std::time::Instant::now();
    let refused = send(
        &app,
        local_sign_in_from("fixture.guess", "not the password at all", "203.0.113.8")?,
    )
    .await?;
    let refused_in = started.elapsed();

    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    assert!(
        refused_in * 4 > checked,
        "refused in {refused_in:?}, checked in {checked:?}"
    );
    Ok(())
}

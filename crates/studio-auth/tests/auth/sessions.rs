use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use sqlx::PgPool;
use studio_auth::error::AuthError;
use studio_auth::http::{
    AuthState, CURRENT_USER_PATH, LOCAL_SIGN_IN_PATH, SIGN_IN_METHOD_PATH, SIGN_OUT_PATH,
    SignInMethod,
};
use studio_auth::local::NewLocalAccount;
use studio_auth::persona::Persona;
use studio_auth::secret::SecretString;
use studio_auth::service;
use studio_auth::session::{SESSION_COOKIE, SESSION_LIFETIME};
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;

use crate::support::{TestResult, auth_app};

const PASSWORD: &str = "fixture password one";

async fn create_faculty(pool: &PgPool) -> Result<(), AuthError> {
    service::create_local_account(
        pool,
        NewLocalAccount {
            username: "fixture.faculty".to_owned(),
            password: SecretString::new(PASSWORD),
            display_name: "Fixture Faculty".to_owned(),
            persona: Persona::Faculty,
        },
        OffsetDateTime::now_utc(),
    )
    .await
    .map(drop)
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn signs_in_a_local_account_with_the_right_password(pool: PgPool) -> TestResult {
    create_faculty(&pool).await?;
    let now = OffsetDateTime::now_utc();

    let session =
        service::sign_in_local(&pool, "fixture.faculty", SecretString::new(PASSWORD), now).await?;

    let principal = service::principal(&pool, &session.token, now)
        .await?
        .ok_or("the new session was not found")?;
    assert_eq!(principal.roles, ["Faculty"]);
    assert_eq!(principal.display_name, "Fixture Faculty");
    assert_eq!(session.expires_at, now + SESSION_LIFETIME);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn refuses_a_wrong_password_and_an_unknown_username_alike(pool: PgPool) -> TestResult {
    create_faculty(&pool).await?;
    let now = OffsetDateTime::now_utc();

    let wrong_password = service::sign_in_local(
        &pool,
        "fixture.faculty",
        SecretString::new("not the password"),
        now,
    )
    .await
    .err();
    let unknown_user =
        service::sign_in_local(&pool, "fixture.nobody", SecretString::new(PASSWORD), now)
            .await
            .err();

    assert!(matches!(wrong_password, Some(AuthError::WrongCredentials)));
    assert!(matches!(unknown_user, Some(AuthError::WrongCredentials)));
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_session_ends_when_its_lifetime_is_over(pool: PgPool) -> TestResult {
    create_faculty(&pool).await?;
    let now = OffsetDateTime::now_utc();
    let session =
        service::sign_in_local(&pool, "fixture.faculty", SecretString::new(PASSWORD), now).await?;

    let later = now + SESSION_LIFETIME + Duration::seconds(1);

    assert_eq!(
        service::principal(&pool, &session.token, later).await?,
        None
    );
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn refuses_a_second_account_with_the_same_username(pool: PgPool) -> TestResult {
    create_faculty(&pool).await?;

    let error = create_faculty(&pool).await.err();

    assert!(matches!(error, Some(AuthError::UsernameTaken(name)) if name == "fixture.faculty"));
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn refuses_a_password_shorter_than_twelve_characters(pool: PgPool) -> TestResult {
    let error = service::create_local_account(
        &pool,
        NewLocalAccount {
            username: "fixture.student".to_owned(),
            password: SecretString::new("short pass"),
            display_name: "Fixture Student".to_owned(),
            persona: Persona::Student,
        },
        OffsetDateTime::now_utc(),
    )
    .await
    .err();

    assert!(matches!(error, Some(AuthError::PasswordTooShort(12))));
    Ok(())
}

fn local_app(pool: PgPool) -> Router {
    auth_app(AuthState::new(pool, SignInMethod::Local))
}

async fn send(app: &Router, request: Request<Body>) -> TestResult<Response> {
    Ok(app.clone().oneshot(request).await?)
}

fn session_cookie(response: &Response) -> TestResult<String> {
    let set_cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .ok_or("no cookie was set")?
        .to_str()?;
    Ok(set_cookie
        .split(';')
        .next()
        .ok_or("empty cookie")?
        .to_owned())
}

fn sign_in_request(password: &str) -> TestResult<Request<Body>> {
    let body = serde_json::json!({ "username": "fixture.faculty", "password": password });
    Ok(Request::post(LOCAL_SIGN_IN_PATH)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))?)
}

fn current_user_request(cookie: &str) -> TestResult<Request<Body>> {
    Ok(Request::get(CURRENT_USER_PATH)
        .header(header::COOKIE, cookie)
        .body(Body::empty())?)
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn sets_a_secure_http_only_same_site_session_cookie(pool: PgPool) -> TestResult {
    create_faculty(&pool).await?;
    let app = local_app(pool);

    let response = send(&app, sign_in_request(PASSWORD)?).await?;

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let set_cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .ok_or("no cookie was set")?
        .to_str()?;
    assert!(set_cookie.starts_with(&format!("{SESSION_COOKIE}=")));
    for attribute in [
        "HttpOnly",
        "Secure",
        "SameSite=Lax",
        "Path=/",
        "Max-Age=43200",
    ] {
        assert!(
            set_cookie.contains(attribute),
            "{attribute} missing from {set_cookie}"
        );
    }
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn reports_the_signed_in_role_and_its_permissions(pool: PgPool) -> TestResult {
    create_faculty(&pool).await?;
    let app = local_app(pool);
    let cookie = session_cookie(&send(&app, sign_in_request(PASSWORD)?).await?)?;

    let response = send(&app, current_user_request(&cookie)?).await?;

    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await?)?;
    assert_eq!(body["roles"], serde_json::json!(["Faculty"]));
    assert_eq!(body["display_name"], "Fixture Faculty");
    assert_eq!(
        body["permissions"],
        serde_json::json!([
            "booking.book_card",
            "booking.book_lab_card",
            "booking.see_sizes",
            "chat.use",
            "compute.research",
            "datasets.publish",
            "datasets.store_more",
            "datasets.use",
            "extensions.install",
            "finetune.open_lab_window",
            "finetune.run",
            "gateway.use",
            "gateway.view_own_usage",
            "insights.weekly_report",
            "kaggle.gpu",
            "kaggle.use",
            "labs.browse_library",
            "labs.create",
            "labs.edit_library",
            "notebooks.open",
            "notifications.set_preferences",
            "people.endorse_request",
            "people.teach",
            "people.view_own_cohorts",
            "planner.book",
            "planner.view",
            "releases.view",
            "shell.navigate"
        ])
    );
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn answers_unauthorized_without_a_session(pool: PgPool) -> TestResult {
    let app = local_app(pool);

    let response = send(&app, Request::get(CURRENT_USER_PATH).body(Body::empty())?).await?;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn answers_unauthorized_for_a_wrong_password(pool: PgPool) -> TestResult {
    create_faculty(&pool).await?;
    let app = local_app(pool);

    let response = send(&app, sign_in_request("not the password")?).await?;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(response.headers().get(header::SET_COOKIE).is_none());
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn pauses_an_account_after_five_wrong_passwords_even_for_the_right_one(
    pool: PgPool,
) -> TestResult {
    create_faculty(&pool).await?;
    let app = local_app(pool);
    for _ in 0..5 {
        let wrong = send(&app, sign_in_request("not the password")?).await?;
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    }

    let response = send(&app, sign_in_request(PASSWORD)?).await?;

    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(response.headers().get(header::SET_COOKIE).is_none());
    let body: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await?)?;
    assert!(
        body["error"]
            .as_str()
            .is_some_and(|text| text.contains("15 minutes")),
        "{body}"
    );
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_right_password_before_the_fifth_mistake_signs_in(pool: PgPool) -> TestResult {
    create_faculty(&pool).await?;
    let app = local_app(pool);
    for _ in 0..4 {
        send(&app, sign_in_request("not the password")?).await?;
    }

    let response = send(&app, sign_in_request(PASSWORD)?).await?;

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn signing_out_ends_the_session(pool: PgPool) -> TestResult {
    create_faculty(&pool).await?;
    let app = local_app(pool);
    let cookie = session_cookie(&send(&app, sign_in_request(PASSWORD)?).await?)?;

    let response = send(
        &app,
        Request::post(SIGN_OUT_PATH)
            .header(header::COOKIE, &cookie)
            .body(Body::empty())?,
    )
    .await?;

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let after = send(&app, current_user_request(&cookie)?).await?;
    assert_eq!(after.status(), StatusCode::UNAUTHORIZED);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn tells_the_browser_to_show_the_local_sign_in_form(pool: PgPool) -> TestResult {
    let app = local_app(pool);

    let response = send(&app, Request::get(SIGN_IN_METHOD_PATH).body(Body::empty())?).await?;

    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await?)?;
    assert_eq!(
        body,
        serde_json::json!({ "method": "local", "emergency": false })
    );
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn removes_expired_sessions_in_batches_and_keeps_live_ones(pool: PgPool) -> TestResult {
    create_faculty(&pool).await?;
    let now = OffsetDateTime::now_utc();
    let live =
        service::sign_in_local(&pool, "fixture.faculty", SecretString::new(PASSWORD), now).await?;
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, expires_at)
         SELECT sha256(convert_to(n::text, 'UTF8')), (SELECT id FROM users LIMIT 1), $1 - interval '1 hour'
         FROM generate_series(1, 5) AS n",
    )
    .bind(now)
    .execute(&pool)
    .await?;

    let removed = service::delete_expired_sessions(&pool, now, 2).await?;

    assert_eq!(removed, 5);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&pool)
        .await?;
    assert_eq!(left, 1);
    assert!(service::principal(&pool, &live.token, now).await?.is_some());
    assert_eq!(service::delete_expired_sessions(&pool, now, 2).await?, 0);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn lists_users_with_the_local_username_of_those_who_have_one(pool: PgPool) -> TestResult {
    create_faculty(&pool).await?;

    let users = service::users(&pool).await?;

    assert_eq!(users.len(), 1);
    assert_eq!(users[0].display_name, "Fixture Faculty");
    assert_eq!(users[0].roles.len(), 1);
    assert_eq!(users[0].roles[0].name, "Faculty");
    assert_eq!(users[0].username.as_deref(), Some("fixture.faculty"));
    Ok(())
}

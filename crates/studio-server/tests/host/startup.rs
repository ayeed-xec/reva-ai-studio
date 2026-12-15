use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::json;
use studio_auth::config::IdentityConfig;
use studio_auth::http::{AuthState, LOCAL_SIGN_IN_PATH, SignInMethod, routes};
use studio_auth::persona::Persona;
use studio_auth::secret::SecretString;
use studio_auth::service;
use studio_sample::Sample;
use studio_server::config::EmergencyAdminConfig;
use studio_server::identity::{self, IdentityError, SignInSources};
use studio_server::settings::sign_in::{ActiveSignIn, SignInMode, SignInSettings};
use tower::ServiceExt;
use url::Url;
use uuid::Uuid;

use crate::support::{TestResult, host, host_serving};

const ADMIN_PASSWORD: &str = "first admin password from the operator";

fn private_file(contents: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("studio-server-{}", Uuid::new_v4()));
    fs::write(&path, contents)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

fn local_accounts(password_file: &std::path::Path) -> Result<IdentityConfig, toml::de::Error> {
    toml::from_str(&format!(
        r#"
adapter = "local"

[[accounts]]
username = "lab.admin"
display_name = "AI Lab Administrator"
persona = "admin"
password_file = "{}"
"#,
        password_file.display()
    ))
}

#[tokio::test]
async fn creates_the_first_admin_from_the_operators_password_file_once() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;
    let password_file = private_file(&format!("{ADMIN_PASSWORD}\n"))?;
    let public_url = Url::parse("https://studio.example.org")?;

    identity::sign_in(
        local_accounts(&password_file)?,
        &public_url,
        host.pool().clone(),
        &host.registry.catalogue(),
    )
    .await?;
    identity::sign_in(
        local_accounts(&password_file)?,
        &public_url,
        host.pool().clone(),
        &host.registry.catalogue(),
    )
    .await?;

    let users = service::users(host.pool()).await?;
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].display_name, "AI Lab Administrator");
    let answer = host
        .send(
            Method::POST,
            LOCAL_SIGN_IN_PATH,
            None,
            Some(&json!({ "username": "lab.admin", "password": ADMIN_PASSWORD })),
        )
        .await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    Ok(())
}

#[tokio::test]
async fn the_emergency_administrator_takes_the_password_in_its_file_at_every_start() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;
    let public_url = Url::parse("https://studio.example.org")?;
    for password in ["first emergency password", "replaced emergency password"] {
        identity::start(
            SignInSources {
                file: None,
                emergency_admin: Some(EmergencyAdminConfig {
                    username: "studio.emergency".to_owned(),
                    password_file: private_file(password)?,
                    also_admit: Vec::new(),
                }),
                saved: None,
            },
            &public_url,
            host.pool().clone(),
            &host.registry.catalogue(),
        )
        .await?;
    }

    let mut answers = Vec::new();
    for password in ["first emergency password", "replaced emergency password"] {
        let body = json!({ "username": "studio.emergency", "password": password });
        answers.push(
            host.send(Method::POST, LOCAL_SIGN_IN_PATH, None, Some(&body))
                .await?
                .status,
        );
    }

    assert_eq!(answers, [StatusCode::UNAUTHORIZED, StatusCode::NO_CONTENT]);
    let users = service::users(host.pool()).await?;
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].roles[0].name, "Admin");
    Ok(())
}

#[tokio::test]
async fn single_sign_on_turned_on_in_the_studio_hands_directory_roles_to_the_studio() -> TestResult
{
    let host = host(vec![Box::new(Sample)]).await?;
    host.sign_in(Persona::Faculty).await?;
    sqlx::query("UPDATE role_assignments SET source = 'directory'")
        .execute(host.pool())
        .await?;
    let saved = ActiveSignIn {
        settings: SignInSettings {
            mode: SignInMode::Entra,
            issuer: Some("https://127.0.0.1:1/fixture-tenant/v2.0".to_owned()),
            client_id: Some("fixture-client-id".to_owned()),
            access_contact: Some("the RACE lab office".to_owned()),
        },
        client_secret: Some(SecretString::new("fixture-client-secret")),
    };

    identity::start(
        SignInSources {
            file: None,
            emergency_admin: None,
            saved: Some(saved),
        },
        &Url::parse("https://studio.example.org")?,
        host.pool().clone(),
        &host.registry.catalogue(),
    )
    .await?;

    let sources: Vec<(String,)> = sqlx::query_as("SELECT source::text FROM role_assignments")
        .fetch_all(host.pool())
        .await?;
    assert_eq!(sources, [("system".to_owned(),)]);
    Ok(())
}

#[tokio::test]
async fn local_account_from_config_holds_its_role() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;
    let password_file = private_file(ADMIN_PASSWORD)?;
    let public_url = Url::parse("https://studio.example.org")?;
    identity::sign_in(
        local_accounts(&password_file)?,
        &public_url,
        host.pool().clone(),
        &host.registry.catalogue(),
    )
    .await?;
    sqlx::query("DELETE FROM role_assignments")
        .execute(host.pool())
        .await?;

    identity::sign_in(
        local_accounts(&password_file)?,
        &public_url,
        host.pool().clone(),
        &host.registry.catalogue(),
    )
    .await?;

    let users = service::users(host.pool()).await?;
    let roles: Vec<&str> = users[0]
        .roles
        .iter()
        .map(|role| role.name.as_str())
        .collect();
    assert_eq!(roles, ["Admin"]);
    Ok(())
}

#[tokio::test]
async fn group_mapped_to_missing_role_fails_startup_with_its_name() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;
    let config: IdentityConfig = toml::from_str(
        r#"
adapter = "oidc"
issuer = "https://login.example.org/fixture-tenant/v2.0"
client_id = "fixture-client-id"
client_secret_file = "/run/secrets/oidc"
access_contact = "the RACE lab office"
groups = { "fixture-group-students" = "student", "fixture-group-staff" = "staff" }
"#,
    )?;

    let refused = identity::sign_in(
        config,
        &Url::parse("https://studio.example.org")?,
        host.pool().clone(),
        &host.registry.catalogue(),
    )
    .await
    .err()
    .map(|error| error.to_string())
    .unwrap_or_default();

    assert!(
        refused.contains("\"fixture-group-staff\"") && refused.contains("\"staff\""),
        "{refused}"
    );
    Ok(())
}

#[tokio::test]
async fn refuses_to_start_with_a_password_file_every_user_can_read() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;
    let password_file = private_file(ADMIN_PASSWORD)?;
    fs::set_permissions(&password_file, fs::Permissions::from_mode(0o644))?;

    let refused = identity::sign_in(
        local_accounts(&password_file)?,
        &Url::parse("https://studio.example.org")?,
        host.pool().clone(),
        &host.registry.catalogue(),
    )
    .await
    .err()
    .map(|error| error.to_string())
    .unwrap_or_default();

    assert!(refused.contains("chmod o-r"), "{refused}");
    assert_eq!(service::users(host.pool()).await?.len(), 0);
    Ok(())
}

#[tokio::test]
async fn serves_the_web_app_for_page_addresses_and_json_errors_for_unknown_api_paths() -> TestResult
{
    let web_dir = std::env::temp_dir().join(format!("studio-web-{}", Uuid::new_v4()));
    fs::create_dir_all(&web_dir)?;
    fs::write(web_dir.join("index.html"), "<div id=\"root\"></div>")?;
    let host = host_serving(vec![Box::new(Sample)], Some(&web_dir)).await?;

    let page = host
        .send(Method::GET, "/admin/monitoring", None, None)
        .await?;
    let unknown_api = host.send(Method::GET, "/api/timetable", None, None).await?;
    let well_known = host
        .send(Method::GET, "/.well-known/jwks.json", None, None)
        .await?;

    assert_eq!(page.status, StatusCode::OK);
    assert_eq!(page.text, "<div id=\"root\"></div>");
    assert_eq!(unknown_api.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown_api.json()?["code"], "not_found");
    assert_eq!(well_known.status, StatusCode::NOT_FOUND);
    assert_eq!(well_known.json()?["code"], "not_found");
    Ok(())
}

fn unreachable_single_sign_on() -> ActiveSignIn {
    ActiveSignIn {
        settings: SignInSettings {
            mode: SignInMode::Entra,
            issuer: Some("https://127.0.0.1:1/fixture-tenant/v2.0".to_owned()),
            client_id: Some("fixture-client-id".to_owned()),
            access_contact: Some("the RACE lab office".to_owned()),
        },
        client_secret: Some(SecretString::new("fixture-client-secret")),
    }
}

async fn local_sign_in(
    auth: AuthState,
    username: &str,
    password: &str,
) -> Result<StatusCode, Box<dyn std::error::Error>> {
    let app = routes(auth)
        .into_iter()
        .fold(Router::new(), |app, (path, route)| app.route(path, route));
    let request = Request::post(LOCAL_SIGN_IN_PATH)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(
            &json!({ "username": username, "password": password }),
        )?))?;
    Ok(app.oneshot(request).await?.status())
}

#[tokio::test]
async fn saved_single_sign_on_that_cannot_start_lets_only_the_emergency_administrator_in()
-> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;
    let password_file = private_file(ADMIN_PASSWORD)?;
    let auth = identity::start(
        SignInSources {
            file: Some(local_accounts(&password_file)?),
            emergency_admin: Some(EmergencyAdminConfig {
                username: "studio.emergency".to_owned(),
                password_file: private_file("the emergency password")?,
                also_admit: Vec::new(),
            }),
            saved: Some(unreachable_single_sign_on()),
        },
        &Url::parse("https://studio.example.org")?,
        host.pool().clone(),
        &host.registry.catalogue(),
    )
    .await?;

    assert!(matches!(auth.method(), SignInMethod::EmergencyOnly));
    assert_eq!(
        local_sign_in(auth.clone(), "lab.admin", ADMIN_PASSWORD).await?,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        local_sign_in(auth, "studio.emergency", "the emergency password").await?,
        StatusCode::NO_CONTENT
    );
    Ok(())
}

#[tokio::test]
async fn the_emergency_username_cannot_take_over_an_existing_account() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;
    let password_file = private_file(ADMIN_PASSWORD)?;
    let public_url = Url::parse("https://studio.example.org")?;
    identity::sign_in(
        local_accounts(&password_file)?,
        &public_url,
        host.pool().clone(),
        &host.registry.catalogue(),
    )
    .await?;

    let started = identity::start(
        SignInSources {
            file: None,
            emergency_admin: Some(EmergencyAdminConfig {
                username: "lab.admin".to_owned(),
                password_file: private_file("a password to take the account")?,
                also_admit: Vec::new(),
            }),
            saved: None,
        },
        &public_url,
        host.pool().clone(),
        &host.registry.catalogue(),
    )
    .await;

    assert!(matches!(
        started,
        Err(IdentityError::EmergencyUsernameTaken(ref name)) if name == "lab.admin"
    ));
    let answer = host
        .send(
            Method::POST,
            LOCAL_SIGN_IN_PATH,
            None,
            Some(&json!({ "username": "lab.admin", "password": ADMIN_PASSWORD })),
        )
        .await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    Ok(())
}

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona;

use super::{expect, manifest};
use crate::support::{Host, TestResult, host_with_extensions};

async fn choose(host: &Host, admin: &str, who: &str) -> TestResult {
    expect(
        host.send_as(
            admin,
            Method::PUT,
            "/api/settings/features/extensions",
            Some(&json!({ "on": true, "policy": { "extensions.faculty_install": who } })),
        )
        .await?,
        StatusCode::OK,
    )?;
    Ok(())
}

async fn holds_install(host: &Host, cookie: &str) -> Result<bool, Box<dyn std::error::Error>> {
    let me = host
        .send_as(cookie, Method::GET, "/api/auth/me", None)
        .await?
        .json()?;
    Ok(me["permissions"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|permission| permission == "extensions.install"))
}

fn add(id: &str) -> Value {
    json!({ "manifest": manifest(id, "http://127.0.0.1:8801") })
}

#[tokio::test]
async fn faculty_add_add_ons_only_when_the_policy_lets_them() -> TestResult {
    let (host, _extensions) = host_with_extensions().await?;
    let admin = host.sign_in(Persona::Admin).await?;
    let faculty = host.sign_in(Persona::Faculty).await?;
    let path = "/api/extensions/faculty-installations";

    let refused = host
        .send_as(&faculty, Method::POST, path, Some(&add("hello")))
        .await?;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert!(!holds_install(&host, &faculty).await?);

    choose(&host, &admin, "faculty_with_approval").await?;

    assert!(holds_install(&host, &faculty).await?);
    let waiting = expect(
        host.send_as(&faculty, Method::POST, path, Some(&add("hello")))
            .await?,
        StatusCode::CREATED,
    )?;
    assert_eq!(waiting["installation"]["state"], "waiting_for_approval");
    assert_eq!(waiting["credentials"], Value::Null);

    choose(&host, &admin, "faculty_without_approval").await?;

    let running = expect(
        host.send_as(&faculty, Method::POST, path, Some(&add("greeter")))
            .await?,
        StatusCode::CREATED,
    )?;
    assert_eq!(running["installation"]["state"], "on");
    assert_eq!(
        running["installation"]["approved_permissions"],
        json!(["shell.navigate"])
    );
    assert_eq!(running["credentials"]["host_url"], "https://studio.test");
    Ok(())
}

#[tokio::test]
async fn turning_add_ons_off_closes_their_pages_and_menu() -> TestResult {
    let (host, _extensions) = host_with_extensions().await?;
    let admin = host.sign_in(Persona::Admin).await?;
    let student = host.sign_in(Persona::Student).await?;

    expect(
        host.send_as(
            &admin,
            Method::PUT,
            "/api/settings/features/extensions",
            Some(&json!({ "on": false })),
        )
        .await?,
        StatusCode::OK,
    )?;

    let pages = host
        .send_as(&student, Method::GET, "/api/extensions/pages", None)
        .await?;
    let proxied = host
        .send_as(&student, Method::GET, "/api/ext/hello/greeting", None)
        .await?;
    let nav = host
        .send_as(&student, Method::GET, "/api/shell/nav", None)
        .await?
        .text;
    assert_eq!(pages.status, StatusCode::FORBIDDEN);
    assert_eq!(pages.json()?["code"], "feature_off");
    assert_eq!(proxied.status, StatusCode::FORBIDDEN);
    assert!(!nav.contains("Add-ons"), "{nav}");
    Ok(())
}

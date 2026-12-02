use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::persona::Persona;

use super::{Fixture, expect, installed, manifest};
use crate::support::{TestResult, host_with_extensions};

#[tokio::test]
async fn installs_from_its_address_and_stays_inactive_until_an_admin_approves() -> TestResult {
    let (host, _extensions) = host_with_extensions().await?;
    let running = Fixture::start().await?;
    let admin = host.sign_in(Persona::Admin).await?;
    let student = host.sign_in(Persona::Student).await?;

    let waiting = expect(
        host.send_as(
            &admin,
            Method::POST,
            "/api/extensions/installations",
            Some(&json!({ "manifest_url": format!("{}/plugin.json", running.base_url) })),
        )
        .await?,
        StatusCode::CREATED,
    )?;
    let before = host
        .send_as(&student, Method::GET, "/api/ext/hello/greeting", None)
        .await?;
    let id = waiting["id"].as_str().ok_or("no installation id")?;
    let approved = expect(
        host.send_as(
            &admin,
            Method::POST,
            &format!("/api/extensions/installations/{id}/approval"),
            Some(&json!({ "permissions": ["shell.navigate"] })),
        )
        .await?,
        StatusCode::OK,
    )?;
    let after = host
        .send_as(&student, Method::GET, "/api/ext/hello/greeting", None)
        .await?;

    assert_eq!(waiting["state"], "waiting_for_approval");
    assert_eq!(
        waiting["requested_permissions"][1],
        json!({ "name": "people.list_users", "description": "See people's names and email addresses" })
    );
    assert_eq!(before.status, StatusCode::NOT_FOUND);
    assert_eq!(approved["installation"]["state"], "on");
    assert_eq!(
        approved["installation"]["approved_permissions"],
        json!(["shell.navigate"])
    );
    assert_eq!(approved["credentials"]["host_url"], "https://studio.test");
    assert_eq!(after.status, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn refuses_a_description_that_breaks_the_protocol_and_says_what_is_wrong() -> TestResult {
    let (host, _extensions) = host_with_extensions().await?;
    let admin = host.sign_in(Persona::Admin).await?;
    let mut broken = manifest("Hello", "http://127.0.0.1:8801/");
    broken["routes"][0]["permission"] = json!("labs.open");

    let refused = host
        .send_as(
            &admin,
            Method::POST,
            "/api/extensions/installations",
            Some(&json!({ "manifest": broken })),
        )
        .await?;
    let message = refused.json()?["message"]
        .as_str()
        .unwrap_or_default()
        .to_owned();

    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert!(message.contains("Its id must be"), "{message}");
    assert!(message.contains("Its base_url must be"), "{message}");
    Ok(())
}

#[tokio::test]
async fn refuses_to_approve_a_permission_the_extension_did_not_ask_for() -> TestResult {
    let (host, _extensions) = host_with_extensions().await?;
    let admin = host.sign_in(Persona::Admin).await?;
    let waiting = expect(
        host.send_as(
            &admin,
            Method::POST,
            "/api/extensions/installations",
            Some(&json!({ "manifest": manifest("hello", "http://127.0.0.1:8801") })),
        )
        .await?,
        StatusCode::CREATED,
    )?;
    let id = waiting["id"].as_str().ok_or("no installation id")?;

    let refused = host
        .send_as(
            &admin,
            Method::POST,
            &format!("/api/extensions/installations/{id}/approval"),
            Some(&json!({ "permissions": ["admin.configure"] })),
        )
        .await?;

    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert_eq!(refused.json()?["code"], "permission_not_requested");
    Ok(())
}

#[tokio::test]
async fn only_an_administrator_installs_or_manages_extensions() -> TestResult {
    let (host, _extensions) = host_with_extensions().await?;
    let faculty = host.sign_in(Persona::Faculty).await?;

    let install = host
        .send_as(
            &faculty,
            Method::POST,
            "/api/extensions/installations",
            Some(&json!({ "manifest": manifest("hello", "http://127.0.0.1:8801") })),
        )
        .await?;
    let list = host
        .send_as(&faculty, Method::GET, "/api/extensions/installations", None)
        .await?;

    assert_eq!(install.status, StatusCode::FORBIDDEN);
    assert_eq!(list.status, StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn removing_an_installation_revokes_its_key_and_its_stored_values() -> TestResult {
    let installed = installed(&["shell.navigate"]).await?;
    expect(
        installed
            .call_host(
                Method::PUT,
                "/api/extensions/v1/kv/greeting",
                Some(&json!({ "value": "hello" })),
            )
            .await?,
        StatusCode::OK,
    )?;

    expect(
        installed
            .host
            .send_as(
                &installed.admin,
                Method::DELETE,
                &format!(
                    "/api/extensions/installations/{}",
                    installed.installation_id
                ),
                None,
            )
            .await?,
        StatusCode::NO_CONTENT,
    )?;
    let after = installed
        .call_host(Method::GET, "/api/extensions/v1/kv/greeting", None)
        .await?;
    let values: i64 = sqlx::query_scalar("SELECT count(*) FROM extension_values")
        .fetch_one(installed.host.pool())
        .await?;

    assert_eq!(after.status, StatusCode::UNAUTHORIZED);
    assert_eq!(values, 0);
    Ok(())
}

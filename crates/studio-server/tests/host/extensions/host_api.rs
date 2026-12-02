use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::service;

use super::{Installed, expect, installed, manifest};
use crate::support::TestResult;

async fn admin_id(installed: &Installed) -> Result<String, Box<dyn std::error::Error>> {
    Ok(service::users(installed.host.pool())
        .await?
        .first()
        .ok_or("no user exists")?
        .id
        .as_uuid()
        .to_string())
}

#[tokio::test]
async fn an_extension_cannot_call_a_host_api_outside_its_approved_permissions() -> TestResult {
    let unapproved = installed(&["shell.navigate", "labs.author"]).await?;
    let approved = installed(&["shell.navigate", "people.list_users"]).await?;
    let unapproved_lookup = format!("/api/extensions/v1/users/{}", admin_id(&unapproved).await?);
    let approved_lookup = format!("/api/extensions/v1/users/{}", admin_id(&approved).await?);

    let refused = unapproved
        .call_host(Method::GET, &unapproved_lookup, None)
        .await?;
    let person = expect(
        approved
            .call_host(Method::GET, &approved_lookup, None)
            .await?,
        StatusCode::OK,
    )?;

    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(refused.json()?["code"], "permission_not_approved");
    assert_eq!(person["display_name"], "Fixture Admin");
    assert_eq!(person["persona"], "admin");
    Ok(())
}

#[tokio::test]
async fn refuses_a_missing_wrong_or_turned_off_key() -> TestResult {
    let installed = installed(&["shell.navigate"]).await?;
    let health = expect(
        installed
            .call_host(Method::GET, "/api/extensions/v1/health", None)
            .await?,
        StatusCode::OK,
    )?;
    let anonymous = installed
        .host
        .send(Method::GET, "/api/extensions/v1/health", None, None)
        .await?;

    expect(
        installed
            .host
            .send_as(
                &installed.admin,
                Method::POST,
                &format!(
                    "/api/extensions/installations/{}/turn-off",
                    installed.installation_id
                ),
                None,
            )
            .await?,
        StatusCode::OK,
    )?;
    let turned_off = installed
        .call_host(Method::GET, "/api/extensions/v1/health", None)
        .await?;

    assert_eq!(
        health["installation_id"],
        installed.installation_id.as_str()
    );
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    assert_eq!(turned_off.status, StatusCode::UNAUTHORIZED);
    assert_eq!(anonymous.json()?["code"], "invalid_installation_token");
    Ok(())
}

#[tokio::test]
async fn keeps_values_per_installation_within_the_protocol_limits() -> TestResult {
    let installed = installed(&["shell.navigate"]).await?;
    let other = expect(
        installed
            .host
            .send_as(
                &installed.admin,
                Method::POST,
                "/api/extensions/installations",
                Some(&json!({ "manifest": manifest("other", "http://127.0.0.1:8802") })),
            )
            .await?,
        StatusCode::CREATED,
    )?;
    let other_token = expect(
        installed
            .host
            .send_as(
                &installed.admin,
                Method::POST,
                &format!(
                    "/api/extensions/installations/{}/approval",
                    other["id"].as_str().unwrap_or_default()
                ),
                Some(&json!({ "permissions": [] })),
            )
            .await?,
        StatusCode::OK,
    )?["credentials"]["installation_token"]
        .as_str()
        .unwrap_or_default()
        .to_owned();

    let stored = expect(
        installed
            .call_host(
                Method::PUT,
                "/api/extensions/v1/kv/counter:labs",
                Some(&json!({ "value": { "count": 3 } })),
            )
            .await?,
        StatusCode::OK,
    )?;
    let read = expect(
        installed
            .call_host(Method::GET, "/api/extensions/v1/kv/counter:labs", None)
            .await?,
        StatusCode::OK,
    )?;
    let mut foreign = crate::support::request(
        Method::GET,
        "/api/extensions/v1/kv/counter:labs",
        None,
        None,
    )?;
    foreign
        .headers_mut()
        .insert("authorization", format!("Bearer {other_token}").parse()?);
    let foreign = crate::support::answer(&installed.host.app, foreign).await?;
    let too_large = installed
        .call_host(
            Method::PUT,
            "/api/extensions/v1/kv/big",
            Some(&json!({ "value": "x".repeat(70_000) })),
        )
        .await?;
    let bad_key = installed
        .call_host(Method::GET, "/api/extensions/v1/kv/no%20spaces", None)
        .await?;
    let deleted = installed
        .call_host(Method::DELETE, "/api/extensions/v1/kv/counter:labs", None)
        .await?;

    assert_eq!(stored["value"], json!({ "count": 3 }));
    assert_eq!(read["value"], json!({ "count": 3 }));
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    assert_eq!(too_large.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(bad_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    Ok(())
}

#[tokio::test]
async fn publishes_events_only_under_the_extensions_own_id() -> TestResult {
    let installed = installed(&["shell.navigate"]).await?;

    let own = installed
        .call_host(
            Method::POST,
            "/api/extensions/v1/events",
            Some(&json!({ "type": "hello.greeted", "data": { "name": "Asha" } })),
        )
        .await?;
    let foreign = installed
        .call_host(
            Method::POST,
            "/api/extensions/v1/events",
            Some(&json!({ "type": "labs.published", "data": {} })),
        )
        .await?;

    assert_eq!(own.status, StatusCode::ACCEPTED);
    assert_eq!(foreign.status, StatusCode::FORBIDDEN);
    assert_eq!(foreign.json()?["code"], "event_outside_namespace");
    Ok(())
}

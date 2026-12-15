use std::error::Error;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::json;
use studio_auth::persona::Persona;
use studio_extension::token::{Persona as TokenPersona, TokenVerifier};
use tokio::net::TcpListener;

use super::{expect, installed, manifest};
use crate::support::{HOST_URL, TestResult, answer, host_with_extensions, request};

#[tokio::test]
async fn forwards_with_a_request_token_the_sdk_accepts_and_without_the_session() -> TestResult {
    let installed = installed(&["shell.navigate", "people.list_users", "labs.author"]).await?;
    let student = installed.host.sign_in(Persona::Student).await?;

    let answer = expect(
        installed
            .host
            .send_as(
                &student,
                Method::GET,
                "/api/ext/hello/greeting?lang=en",
                None,
            )
            .await?,
        StatusCode::OK,
    )?;
    let seen = installed.running.fixture.take("/greeting");
    let request = seen.first().ok_or("the extension saw no request")?;
    let token = request
        .headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or("the request carried no bearer token")?;
    let verifier = TokenVerifier::new(
        HOST_URL,
        "hello",
        ["shell.navigate", "people.list_users", "labs.author"],
        &installed.key_set().await?,
    );
    let context = verifier.verify(token, installed.now())?;

    assert_eq!(answer, json!({ "method": "GET", "path": "/greeting" }));
    assert_eq!(context.persona, TokenPersona::Student);
    assert_eq!(context.installation_id, installed.installation_id);
    assert_eq!(
        context.permissions.into_iter().collect::<Vec<_>>(),
        ["shell.navigate"]
    );
    assert!(request.headers.get(header::COOKIE).is_none());
    Ok(())
}

#[tokio::test]
async fn refuses_a_route_the_person_may_not_use_or_the_admin_did_not_approve() -> TestResult {
    let installed = installed(&["shell.navigate", "people.list_users"]).await?;
    let student = installed.host.sign_in(Persona::Student).await?;
    let faculty = installed.host.sign_in(Persona::Faculty).await?;

    let student_drafts = installed
        .host
        .send_as(&student, Method::GET, "/api/ext/hello/drafts", None)
        .await?;
    let faculty_drafts = installed
        .host
        .send_as(&faculty, Method::GET, "/api/ext/hello/drafts", None)
        .await?;
    let undeclared = installed
        .host
        .send_as(&faculty, Method::GET, "/api/ext/hello/secrets", None)
        .await?;
    let escaping = installed
        .host
        .send_as(
            &faculty,
            Method::POST,
            "/api/ext/hello/notes/..",
            Some(&json!({})),
        )
        .await?;
    let anonymous = installed
        .host
        .send(Method::GET, "/api/ext/hello/greeting", None, None)
        .await?;

    assert_eq!(student_drafts.status, StatusCode::FORBIDDEN);
    assert_eq!(faculty_drafts.status, StatusCode::FORBIDDEN);
    assert_eq!(undeclared.status, StatusCode::NOT_FOUND);
    assert_eq!(escaping.status, StatusCode::NOT_FOUND);
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    assert_eq!(installed.running.fixture.take("/drafts").len(), 0);
    Ok(())
}

#[tokio::test]
async fn every_proxied_call_is_in_the_audit_log_once() -> TestResult {
    let installed = installed(&["shell.navigate"]).await?;
    let student = installed.host.sign_in(Persona::Student).await?;

    expect(
        installed
            .host
            .send_as(&student, Method::GET, "/api/ext/hello/greeting", None)
            .await?,
        StatusCode::OK,
    )?;
    expect(
        installed
            .host
            .send_as(
                &student,
                Method::POST,
                "/api/ext/hello/notes/7",
                Some(&json!({ "text": "hi" })),
            )
            .await?,
        StatusCode::OK,
    )?;
    let calls = expect(
        installed
            .host
            .send_as(
                &installed.admin,
                Method::GET,
                &format!(
                    "/api/extensions/installations/{}/calls",
                    installed.installation_id
                ),
                None,
            )
            .await?,
        StatusCode::OK,
    )?;
    let recorded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE path LIKE '/api/ext/%'")
            .fetch_one(installed.host.pool())
            .await?;

    assert_eq!(recorded, 2);
    assert_eq!(calls["calls"][0]["method"], "POST");
    assert_eq!(calls["calls"][0]["path"], "/api/ext/hello/notes/7");
    assert_eq!(calls["calls"][0]["status"], 200);
    assert_eq!(calls["calls"][1]["path"], "/api/ext/hello/greeting");
    Ok(())
}

#[tokio::test]
async fn a_down_extension_answers_unavailable_without_affecting_core_routes() -> TestResult {
    let installed = installed(&["shell.navigate"]).await?;
    let student = installed.host.sign_in(Persona::Student).await?;
    installed.running.fixture.set_healthy(false);
    for _ in 0..3 {
        installed.extensions.poll_health().await?;
    }

    let down = installed
        .host
        .send_as(&student, Method::GET, "/api/ext/hello/greeting", None)
        .await?;
    let navigation = installed
        .host
        .send_as(&student, Method::GET, "/api/shell/nav", None)
        .await?;
    let liveness = installed
        .host
        .send(Method::GET, "/healthz", None, None)
        .await?;
    installed.running.fixture.set_healthy(true);
    installed.extensions.poll_health().await?;
    let back = installed
        .host
        .send_as(&student, Method::GET, "/api/ext/hello/greeting", None)
        .await?;

    assert_eq!(down.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(down.json()?["code"], "extension_unavailable");
    assert_eq!(installed.running.fixture.take("/greeting").len(), 1);
    assert_eq!(navigation.status, StatusCode::OK);
    assert_eq!(liveness.status, StatusCode::OK);
    assert_eq!(back.status, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn an_extension_that_is_not_listening_answers_unavailable() -> TestResult {
    let (host, _extensions) = host_with_extensions().await?;
    let closed = TcpListener::bind("127.0.0.1:0").await?.local_addr()?;
    let admin = host.sign_in(Persona::Admin).await?;
    let waiting = expect(
        host.send_as(
            &admin,
            Method::POST,
            "/api/extensions/installations",
            Some(&json!({ "manifest": manifest("hello", &format!("http://{closed}")) })),
        )
        .await?,
        StatusCode::CREATED,
    )?;
    expect(
        host.send_as(
            &admin,
            Method::POST,
            &format!(
                "/api/extensions/installations/{}/approval",
                waiting["id"].as_str().unwrap_or_default()
            ),
            Some(&json!({ "permissions": ["shell.navigate"] })),
        )
        .await?,
        StatusCode::OK,
    )?;

    let answer = host
        .send_as(&admin, Method::GET, "/api/ext/hello/greeting", None)
        .await?;

    assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(answer.json()?["code"], "extension_unavailable");
    Ok(())
}

#[tokio::test]
async fn a_turned_off_extension_is_refused_until_it_is_turned_on() -> TestResult {
    let installed = installed(&["shell.navigate"]).await?;
    let switch = |action: &str| {
        format!(
            "/api/extensions/installations/{}/{action}",
            installed.installation_id
        )
    };
    expect(
        installed
            .host
            .send_as(&installed.admin, Method::POST, &switch("turn-off"), None)
            .await?,
        StatusCode::OK,
    )?;

    let off = installed
        .host
        .send_as(
            &installed.admin,
            Method::GET,
            "/api/ext/hello/greeting",
            None,
        )
        .await?;
    expect(
        installed
            .host
            .send_as(&installed.admin, Method::POST, &switch("turn-on"), None)
            .await?,
        StatusCode::OK,
    )?;
    let on = installed
        .host
        .send_as(
            &installed.admin,
            Method::GET,
            "/api/ext/hello/greeting",
            None,
        )
        .await?;

    assert_eq!(off.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(off.json()?["code"], "extension_turned_off");
    assert_eq!(on.status, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn shows_pages_sandboxed_and_lists_them_for_people_who_may_open_them() -> TestResult {
    let installed = installed(&["shell.navigate"]).await?;
    let student = installed.host.sign_in(Persona::Student).await?;

    let pages = expect(
        installed
            .host
            .send_as(&student, Method::GET, "/api/extensions/pages", None)
            .await?,
        StatusCode::OK,
    )?;
    let page = installed
        .host
        .send_as(&student, Method::GET, "/api/ext/hello/hello", None)
        .await?;
    let navigation = expect(
        installed
            .host
            .send_as(&student, Method::GET, "/api/shell/nav", None)
            .await?,
        StatusCode::OK,
    )?;

    assert_eq!(
        pages["pages"],
        json!([{ "extension_id": "hello", "extension_name": "Hello", "label": "Hello", "section": "Extensions", "path": "/hello" }])
    );
    assert_eq!(page.status, StatusCode::OK);
    assert_eq!(
        page.headers
            .get(header::CONTENT_SECURITY_POLICY)
            .and_then(|value| value.to_str().ok()),
        Some("sandbox allow-scripts allow-forms allow-popups allow-popups-to-escape-sandbox")
    );
    assert!(!navigation.to_string().contains("\"path\":\"/addons\""));
    assert!(!navigation.to_string().contains("/admin/addons"));
    Ok(())
}

fn form_post(cookie: &str, site: &str, origin: &str) -> Result<Request<Body>, Box<dyn Error>> {
    let mut post = request(
        Method::POST,
        "/api/ext/hello/notes/n1",
        None,
        Some(&json!({})),
    )?;
    let headers = post.headers_mut();
    headers.insert(header::COOKIE, cookie.parse()?);
    headers.insert(header::HOST, "studio.example.org".parse()?);
    headers.insert("sec-fetch-site", site.parse()?);
    headers.insert(header::ORIGIN, origin.parse()?);
    Ok(post)
}

#[tokio::test]
async fn takes_a_form_the_shell_relays_but_not_one_the_frame_or_another_site_posts() -> TestResult {
    let installed = installed(&["shell.navigate", "people.list_users", "labs.author"]).await?;
    let student = installed.host.sign_in(Persona::Student).await?;

    for origin in ["null", "https://elsewhere.example.net"] {
        let refused = answer(
            &installed.host.app,
            form_post(&student, "cross-site", origin)?,
        )
        .await?;

        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{origin}");
        assert_eq!(refused.json()?["code"], "cross_site_request");
    }
    assert_eq!(installed.running.fixture.take("/notes/n1").len(), 0);

    let relayed = answer(
        &installed.host.app,
        form_post(&student, "same-origin", "https://studio.example.org")?,
    )
    .await?;

    assert_eq!(relayed.status, StatusCode::OK);
    assert_eq!(
        relayed.json()?,
        json!({ "method": "POST", "path": "/notes/n1" })
    );
    assert_eq!(installed.running.fixture.take("/notes/n1").len(), 1);
    Ok(())
}

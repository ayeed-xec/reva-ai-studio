use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona;
use studio_sample::{READ, Sample};

use crate::support::{TestResult, caller, host, r0_host};

async fn navigation_of(persona: Persona) -> Result<Value, Box<dyn std::error::Error>> {
    let r0 = r0_host().await?;
    let cookie = r0.host.sign_in(persona).await?;
    let answer = r0
        .host
        .send_as(&cookie, Method::GET, "/api/shell/nav", None)
        .await?;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    answer.json()
}

fn home() -> Value {
    json!({ "title": null, "entries": [{ "plugin": "home", "label": "Home", "path": "/" }] })
}

fn ai() -> Value {
    json!({ "title": "AI", "entries": [
        { "plugin": "chat", "label": "Chat", "path": "/chat" },
        { "plugin": "chat", "label": "Models", "path": "/models" },
    ] })
}

fn compute() -> Value {
    json!({ "title": "Compute", "entries": [
        { "plugin": "people", "label": "Request GPU hours", "path": "/gpu-hours" },
    ] })
}

fn about() -> Value {
    json!({ "title": "About", "entries": [
        { "plugin": "releases", "label": "What's built", "path": "/releases" },
    ] })
}

#[tokio::test]
async fn a_student_sees_chat_models_and_releases_but_no_administration() -> TestResult {
    let nav = navigation_of(Persona::Student).await?;

    assert_eq!(
        nav,
        json!({
            "person": { "display_name": "Fixture Student", "roles": ["Student"] },
            "sections": [home(), ai(), compute(), about()],
        })
    );
    Ok(())
}

#[tokio::test]
async fn a_faculty_member_also_sees_their_batches_under_teaching() -> TestResult {
    let nav = navigation_of(Persona::Faculty).await?;

    assert_eq!(nav["person"]["roles"], json!(["Faculty"]));
    assert_eq!(
        nav["sections"],
        json!([
            home(),
            ai(),
            { "title": "Teaching", "entries": [
                { "plugin": "people", "label": "My batches", "path": "/batches" },
                { "plugin": "people", "label": "Endorse GPU hours", "path": "/endorse-hours" },
            ] },
            about(),
        ])
    );
    Ok(())
}

#[tokio::test]
async fn an_admin_also_sees_monitoring_people_and_batches_under_administration() -> TestResult {
    let nav = navigation_of(Persona::Admin).await?;

    assert_eq!(
        nav["sections"],
        json!([
            home(),
            ai(),
            { "title": "Administration", "entries": [
                { "plugin": "monitoring", "label": "GPU monitoring", "path": "/admin/monitoring" },
                { "plugin": "people", "label": "People", "path": "/admin/users" },
                { "plugin": "people", "label": "Batches", "path": "/admin/batches" },
                { "plugin": "people", "label": "Requests", "path": "/admin/requests" },
                { "plugin": "settings", "label": "Features", "path": "/admin/settings/features" },
            ] },
            about(),
        ])
    );
    Ok(())
}

#[tokio::test]
async fn a_researcher_sees_home_chat_the_gpu_hour_request_and_their_release() -> TestResult {
    let nav = navigation_of(Persona::Researcher).await?;

    assert_eq!(nav["sections"], json!([home(), ai(), compute(), about()]));
    Ok(())
}

#[tokio::test]
async fn navigation_requires_the_shell_permission() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;

    let answer = host
        .send(Method::GET, "/api/shell/nav", Some(caller(&[READ])), None)
        .await?;

    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    Ok(())
}

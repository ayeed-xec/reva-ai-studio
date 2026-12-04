use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use studio_auth::http::LOCAL_SIGN_IN_PATH;
use studio_auth::persona::Persona::{self, Admin, Faculty, Researcher, Student};
use studio_db::store;
use studio_ports::inference::InferenceError;
use studio_ports::metrics::{GpuMetric, MetricsError, Point};
use time::OffsetDateTime;

use crate::support::{PASSWORD, STUDENT_MODEL, TestResult, r0_host};

const PERSONAS: [Persona; 4] = [Student, Faculty, Researcher, Admin];

struct R0Route {
    method: Method,
    path: &'static str,
    body: Option<Value>,
    allowed: &'static [Persona],
}

fn question() -> Value {
    json!({
        "model": STUDENT_MODEL,
        "messages": [{ "role": "user", "content": "What is gradient descent?" }],
    })
}

fn r0_routes() -> Vec<R0Route> {
    let route = |method, path, body, allowed| R0Route {
        method,
        path,
        body,
        allowed,
    };
    vec![
        route(
            Method::GET,
            "/api/shell/nav",
            None,
            &[Student, Faculty, Researcher, Admin],
        ),
        route(
            Method::GET,
            "/api/chat/models",
            None,
            &[Student, Faculty, Admin],
        ),
        route(
            Method::POST,
            "/api/chat/completions",
            Some(question()),
            &[Student, Faculty, Admin],
        ),
        route(Method::GET, "/api/monitoring/gpus", None, &[Admin]),
        route(Method::GET, "/api/people/users", None, &[Admin]),
        route(
            Method::GET,
            "/api/releases/status",
            None,
            &[Student, Faculty, Admin],
        ),
    ]
}

#[tokio::test]
async fn every_r0_route_answers_each_persona_as_its_permissions_allow() -> TestResult {
    let r0 = r0_host().await?;
    for persona in PERSONAS {
        let cookie = r0.host.sign_in(persona).await?;
        for route in r0_routes() {
            let answer = r0
                .host
                .send_as(
                    &cookie,
                    route.method.clone(),
                    route.path,
                    route.body.as_ref(),
                )
                .await?;
            let expected = if route.allowed.contains(&persona) {
                StatusCode::OK
            } else {
                StatusCode::FORBIDDEN
            };
            assert_eq!(
                answer.status, expected,
                "{persona:?} {} {}: {}",
                route.method, route.path, answer.text
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn every_r0_route_asks_a_visitor_without_a_session_to_sign_in() -> TestResult {
    let r0 = r0_host().await?;

    for route in r0_routes() {
        let answer = r0
            .host
            .send(route.method.clone(), route.path, None, route.body.as_ref())
            .await?;

        assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{}", route.path);
    }
    Ok(())
}

#[tokio::test]
async fn an_ended_session_is_treated_as_signed_out() -> TestResult {
    let r0 = r0_host().await?;
    let cookie = r0.host.sign_in(Admin).await?;
    r0.host
        .send_as(&cookie, Method::POST, "/api/auth/sign-out", None)
        .await?;

    let answer = r0
        .host
        .send_as(&cookie, Method::GET, "/api/people/users", None)
        .await?;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn signing_in_through_the_host_is_audited_without_the_password() -> TestResult {
    let r0 = r0_host().await?;
    r0.host.sign_in(Student).await?;

    let answer = r0
        .host
        .send(
            Method::POST,
            LOCAL_SIGN_IN_PATH,
            None,
            Some(&json!({ "username": "fixture.student", "password": PASSWORD })),
        )
        .await?;

    let audit = store::audit_by_request(r0.host.pool(), answer.request_id()?).await?;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].path, LOCAL_SIGN_IN_PATH);
    assert_eq!(audit[0].plugin, None);
    assert_eq!(audit[0].status, Some(204));
    assert!(!format!("{:?}", audit[0]).contains(PASSWORD));
    Ok(())
}

#[tokio::test]
async fn chat_lists_the_student_models() -> TestResult {
    let r0 = r0_host().await?;
    let cookie = r0.host.sign_in(Faculty).await?;

    let answer = r0
        .host
        .send_as(&cookie, Method::GET, "/api/chat/models", None)
        .await?;

    assert_eq!(
        answer.json()?,
        json!({ "models": [{ "id": STUDENT_MODEL }], "embedding_models": [] })
    );
    Ok(())
}

#[tokio::test]
async fn chat_streams_the_answer_token_by_token_and_then_its_usage() -> TestResult {
    let r0 = r0_host().await?;
    let cookie = r0.host.sign_in(Student).await?;

    let answer = r0
        .host
        .send_as(
            &cookie,
            Method::POST,
            "/api/chat/completions",
            Some(&question()),
        )
        .await?;

    assert_eq!(answer.headers[header::CONTENT_TYPE], "text/event-stream");
    let tokens: Vec<&str> = answer
        .text
        .split("\n\n")
        .filter_map(|event| event.strip_prefix("event: token\ndata: "))
        .collect();
    assert_eq!(
        tokens,
        [
            r#"{"text":"Gradient"}"#,
            r#"{"text":" descent"}"#,
            r#"{"text":" steps"}"#,
            r#"{"text":" downhill."}"#,
        ]
    );
    assert!(answer.text.contains(
        "event: done\ndata: {\"reason\":\"stop\",\"prompt_tokens\":4,\"completion_tokens\":4}"
    ));
    Ok(())
}

#[tokio::test]
async fn chat_refuses_a_conversation_that_does_not_end_with_a_question() -> TestResult {
    let r0 = r0_host().await?;
    let cookie = r0.host.sign_in(Student).await?;
    let body = json!({
        "model": STUDENT_MODEL,
        "messages": [{ "role": "assistant", "content": "Ask me anything." }],
    });

    let answer = r0
        .host
        .send_as(&cookie, Method::POST, "/api/chat/completions", Some(&body))
        .await?;

    assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(answer.json()?["code"], "no_question");
    Ok(())
}

#[tokio::test]
async fn chat_says_when_the_model_service_cannot_be_reached() -> TestResult {
    let r0 = r0_host().await?;
    let cookie = r0.host.sign_in(Student).await?;
    r0.inference
        .faults()
        .fail_every_call(InferenceError::Unavailable("connection refused".to_owned()));

    let answer = r0
        .host
        .send_as(
            &cookie,
            Method::POST,
            "/api/chat/completions",
            Some(&question()),
        )
        .await?;

    assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(answer.json()?["code"], "inference_unavailable");
    Ok(())
}

#[tokio::test]
async fn monitoring_reports_four_gpus_and_no_data_where_a_series_is_missing() -> TestResult {
    let r0 = r0_host().await?;
    let cookie = r0.host.sign_in(Admin).await?;
    let at = OffsetDateTime::from_unix_timestamp(1_796_115_000)?;
    for (metric, value) in [
        (GpuMetric::MemoryUsed, 21_474_836_480.0),
        (GpuMetric::Utilisation, 87.0),
        (GpuMetric::Temperature, 64.0),
        (GpuMetric::Power, 280.5),
    ] {
        r0.metrics
            .record_gpu(&r0.gpus[0], metric, [Point { at, value }]);
    }

    let answer = r0
        .host
        .send_as(&cookie, Method::GET, "/api/monitoring/gpus", None)
        .await?;

    let board = answer.json()?;
    assert_eq!(board["gpus"].as_array().map(Vec::len), Some(4));
    assert_eq!(
        board["gpus"][0],
        json!({
            "node": "gpu-node-a", "index": 0, "mig_instance": null,
            "memory_used_bytes": 21_474_836_480.0, "utilisation_percent": 87.0,
            "temperature_celsius": 64.0, "power_watts": 280.5,
        })
    );
    assert_eq!(
        board["gpus"][3],
        json!({
            "node": "gpu-node-b", "index": 1, "mig_instance": 2,
            "memory_used_bytes": null, "utilisation_percent": null,
            "temperature_celsius": null, "power_watts": null,
        })
    );
    assert_eq!(board["read_at"], "2026-12-01T09:00:00Z");
    Ok(())
}

#[tokio::test]
async fn monitoring_says_when_prometheus_cannot_be_reached() -> TestResult {
    let r0 = r0_host().await?;
    let cookie = r0.host.sign_in(Admin).await?;
    r0.metrics
        .faults()
        .fail_every_call(MetricsError::Unavailable("timed out".to_owned()));

    let answer = r0
        .host
        .send_as(&cookie, Method::GET, "/api/monitoring/gpus", None)
        .await?;

    assert_eq!(answer.status, StatusCode::OK);
    let board = answer.json()?;
    assert_eq!(board["gpus"][0]["temperature_celsius"], Value::Null);
    assert!(
        board["problem"]
            .as_str()
            .is_some_and(|problem| problem.contains("timed out"))
    );
    Ok(())
}

#[tokio::test]
async fn the_users_page_lists_every_account_with_its_role() -> TestResult {
    let r0 = r0_host().await?;
    let cookie = r0.host.sign_in(Admin).await?;
    r0.host.sign_in(Student).await?;

    let answer = r0
        .host
        .send_as(&cookie, Method::GET, "/api/people/users", None)
        .await?;

    let users = answer.json()?;
    let listed: Vec<(&str, &str, &str)> = users["users"]
        .as_array()
        .ok_or("no users array")?
        .iter()
        .map(|user| {
            (
                user["display_name"].as_str().unwrap_or_default(),
                user["roles"][0]["key"].as_str().unwrap_or_default(),
                user["username"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("Fixture Admin", "admin", "fixture.admin"),
            ("Fixture Student", "student", "fixture.student"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn release_status_starts_with_r0() -> TestResult {
    let r0 = r0_host().await?;
    let cookie = r0.host.sign_in(Student).await?;

    let answer = r0
        .host
        .send_as(&cookie, Method::GET, "/api/releases/status", None)
        .await?;

    let status = answer.json()?;
    assert_eq!(status["releases"][0]["id"], "R0");
    assert_eq!(status["releases"][0]["tag"], "v0.1.0");
    assert_eq!(status["releases"].as_array().map(Vec::len), Some(5));
    assert_eq!(status["releases"][0]["state"], "released");
    assert_ne!(
        status["releases"][0]["features"].as_array().map(Vec::len),
        Some(0)
    );
    Ok(())
}

use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_db::store;
use studio_sample::{READ, SIGNAL, Sample};

use crate::support::{TestResult, caller, host};

#[tokio::test]
async fn the_sample_route_answers_a_caller_holding_its_permission() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;
    let reader = caller(&[READ]);
    let user = reader.user();

    let answer = host
        .send(Method::GET, "/api/sample/caller", Some(reader), None)
        .await?;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.json()?, json!({ "user_id": user.as_uuid() }));
    Ok(())
}

#[tokio::test]
async fn a_write_through_a_plugin_route_is_audited_with_its_caller_and_outcome() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;
    let signaller = caller(&[SIGNAL]);
    let user = signaller.user();

    let answer = host
        .send(
            Method::POST,
            "/api/sample/signals",
            Some(signaller),
            Some(&json!({ "text": "ready" })),
        )
        .await?;

    assert_eq!(answer.status, StatusCode::ACCEPTED);
    let audit = store::audit_by_request(host.pool(), answer.request_id()?).await?;
    assert_eq!(audit.len(), 1);
    let event = &audit[0];
    assert_eq!(event.actor, Some(user.as_uuid()));
    assert_eq!(event.method, "POST");
    assert_eq!(event.path, "/api/sample/signals");
    assert_eq!(event.plugin.as_deref(), Some("sample"));
    assert_eq!(event.status, Some(202));
    Ok(())
}

#[tokio::test]
async fn a_caller_without_the_route_permission_is_refused_and_the_attempt_audited() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;

    let answer = host
        .send(
            Method::POST,
            "/api/sample/signals",
            Some(caller(&[READ])),
            Some(&json!({ "text": "ready" })),
        )
        .await?;

    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    assert_eq!(answer.json()?["code"], "forbidden");
    let audit = store::audit_by_request(host.pool(), answer.request_id()?).await?;
    assert_eq!(
        audit.iter().map(|event| event.status).collect::<Vec<_>>(),
        [Some(403)]
    );
    Ok(())
}

#[tokio::test]
async fn a_request_without_a_signed_in_caller_is_asked_to_sign_in() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;

    let answer = host
        .send(Method::GET, "/api/sample/caller", None, None)
        .await?;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        answer.json()?,
        json!({ "code": "sign_in_required", "message": "Sign in to continue." })
    );
    Ok(())
}

#[tokio::test]
async fn reads_leave_no_audit_record() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;

    let answer = host
        .send(
            Method::GET,
            "/api/sample/caller",
            Some(caller(&[READ])),
            None,
        )
        .await?;

    assert!(
        store::audit_by_request(host.pool(), answer.request_id()?)
            .await?
            .is_empty()
    );
    Ok(())
}

#[tokio::test]
async fn an_unknown_path_answers_not_found_in_the_error_shape() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;

    let answer = host
        .send(Method::GET, "/api/timetable", Some(caller(&[READ])), None)
        .await?;

    assert_eq!(answer.status, StatusCode::NOT_FOUND);
    assert_eq!(answer.json()?["code"], "not_found");
    Ok(())
}

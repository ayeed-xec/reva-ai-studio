use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_ports::inference::InferenceError;
use time::Duration;

use crate::support::{TestResult, admin, backend, lab, question, student, words};

#[tokio::test]
async fn a_lab_token_applies_the_labs_caps_and_class() -> TestResult {
    let lab = lab(backend()?.with_reply(words(100))).await?;
    lab.set_lab("g09-sentiment", "live_class", 48).await?;
    let ananya = student();
    let token = lab.mint(&ananya, "g09-sentiment").await?;

    let reply = lab
        .ask(&ananya, &question("Classify this review."), Some(&token))
        .await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    assert_eq!(reply.header("x-studio-max-tokens"), Some("48"));
    let rows = lab.usage_rows(1).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].user_id, ananya.user().as_uuid());
    assert_eq!(rows[0].lab_id.as_deref(), Some("g09-sentiment"));
    assert_eq!(rows[0].priority, "live_class");
    assert_eq!(rows[0].outcome, "cut_short");
    assert_eq!(rows[0].completion_tokens, 48);
    Ok(())
}

#[tokio::test]
async fn a_lab_without_caps_of_its_own_uses_the_defaults_as_graded_work() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = student();
    let token = lab.mint(&ananya, "g03-plantvillage").await?;

    let reply = lab.ask(&ananya, &question("Hi"), Some(&token)).await?;

    assert_eq!(reply.header("x-studio-max-tokens"), Some("128"));
    let rows = lab.usage_rows(1).await?;
    assert_eq!(rows[0].priority, "graded_work");
    assert_eq!(rows[0].requested_completion_tokens, None);
    assert_eq!(rows[0].granted_completion_tokens, 128);
    Ok(())
}

#[tokio::test]
async fn a_lab_token_works_only_for_the_person_it_was_minted_for() -> TestResult {
    let lab = lab(backend()?).await?;
    let token = lab.mint(&student(), "g09-sentiment").await?;

    let reply = lab.ask(&student(), &question("Hi"), Some(&token)).await?;

    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    assert_eq!(reply.json()?["error"]["code"], "invalid_lab_token");
    Ok(())
}

#[tokio::test]
async fn a_revoked_lab_token_is_refused() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = student();
    let token = lab.mint(&ananya, "g09-sentiment").await?;
    let listed = lab
        .call(&ananya, Method::GET, "/api/gateway/tokens", None)
        .await?
        .json()?;
    let id = listed["tokens"][0]["id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();

    let revoked = lab
        .call(
            &ananya,
            Method::DELETE,
            &format!("/api/gateway/tokens/{id}"),
            None,
        )
        .await?;
    let reply = lab.ask(&ananya, &question("Hi"), Some(&token)).await?;

    assert_eq!(revoked.status, StatusCode::NO_CONTENT);
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn a_lab_token_expires_after_twelve_hours() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = student();
    let token = lab.mint(&ananya, "g09-sentiment").await?;

    lab.clock.advance(Duration::hours(12));
    let reply = lab.ask(&ananya, &question("Hi"), Some(&token)).await?;

    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn personal_caps_take_the_place_of_the_labs_caps() -> TestResult {
    let lab = lab(backend()?.with_reply(words(400))).await?;
    lab.set_lab("g09-sentiment", "live_class", 48).await?;
    let ananya = student();
    let saved = lab
        .call(
            &admin(),
            Method::PUT,
            &format!("/api/gateway/people/{}", ananya.user().as_uuid()),
            Some(&json!({
                "caps": { "prompt_tokens": 2048, "completion_tokens": 256 },
                "reason": "Exam adjustment approved by the department"
            })),
        )
        .await?;
    let token = lab.mint(&ananya, "g09-sentiment").await?;

    let in_lab = lab.ask(&ananya, &question("Hi"), Some(&token)).await?;
    let in_playground = lab.ask(&ananya, &question("Hi"), None).await?;

    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    assert_eq!(in_lab.header("x-studio-max-tokens"), Some("256"));
    assert_eq!(in_playground.header("x-studio-max-tokens"), Some("256"));
    Ok(())
}

#[tokio::test]
async fn refuses_settings_that_give_a_class_more_slots_than_the_total() -> TestResult {
    let lab = lab(backend()?).await?;
    let admin = admin();
    let mut settings = lab
        .call(&admin, Method::GET, "/api/gateway/settings", None)
        .await?
        .json()?;
    settings["max_in_flight"] = json!(8);
    settings["slots"]["live_class"] = json!(16);

    let reply = lab
        .call(
            &admin,
            Method::PUT,
            "/api/gateway/settings",
            Some(&settings),
        )
        .await?;

    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.json()?["code"], "invalid_settings");
    Ok(())
}

#[tokio::test]
async fn the_queue_shows_the_configured_capacity_before_any_request() -> TestResult {
    let lab = lab(backend()?).await?;

    let queue = lab
        .call(&admin(), Method::GET, "/api/gateway/queue", None)
        .await?
        .json()?;

    assert_eq!(queue["capacity"], 64);
    assert_eq!(queue["classes"]["playground"]["slots"], 4);
    Ok(())
}

#[tokio::test]
async fn a_lab_cannot_be_given_the_playground_class() -> TestResult {
    let lab = lab(backend()?).await?;

    let refused = lab.set_lab("g09-sentiment", "playground", 64).await;

    assert!(refused.is_err());
    Ok(())
}

#[tokio::test]
async fn a_student_cannot_change_the_gateway_settings() -> TestResult {
    let lab = lab(backend()?).await?;

    let reply = lab
        .call(
            &student(),
            Method::PUT,
            "/api/gateway/settings",
            Some(&json!({})),
        )
        .await?;

    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn reports_usage_by_class_with_clamped_and_cut_short_counts() -> TestResult {
    let lab = lab(backend()?.with_reply(words(200))).await?;
    let mut greedy = question("Write everything.");
    greedy["max_tokens"] = json!(1000);
    lab.ask(&student(), &greedy, None).await?;
    lab.ask(&student(), &question("Hi"), None).await?;
    lab.usage_rows(2).await?;

    let report = lab
        .call(&admin(), Method::GET, "/api/gateway/usage", None)
        .await?
        .json()?;

    let playground: &Value = &report["classes"][0];
    assert_eq!(playground["priority"], "playground");
    assert_eq!(playground["requests"], 2);
    assert_eq!(playground["clamped"], 1);
    assert_eq!(playground["cut_short"], 2);
    assert_eq!(playground["completion_tokens"], 256);
    Ok(())
}

#[tokio::test]
async fn a_warm_up_is_queued_once_per_minute() -> TestResult {
    let lab = lab(backend()?).await?;
    let admin = admin();

    let first = lab
        .call(&admin, Method::POST, "/api/gateway/warm-up", None)
        .await?;
    let second = lab
        .call(&admin, Method::POST, "/api/gateway/warm-up", None)
        .await?;
    let queued: i64 =
        sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'gateway.warm_up'")
            .fetch_one(lab.state.db.pool())
            .await?;

    assert_eq!(first.status, StatusCode::ACCEPTED);
    assert_eq!(second.status, StatusCode::ACCEPTED);
    assert_eq!(queued, 1);
    Ok(())
}

#[tokio::test]
async fn the_warm_up_job_fails_while_the_model_service_is_down_and_passes_once_back() -> TestResult
{
    let backend = backend()?;
    backend
        .faults()
        .fail_next_call(InferenceError::Unavailable("router restarting".to_owned()));
    let lab = lab(backend).await?;
    let job = &lab.jobs[0];

    let while_down = job.run(Value::Null, lab.state.clone()).await;
    let once_back = job.run(Value::Null, lab.state.clone()).await;

    assert_eq!(job.kind(), "gateway.warm_up");
    assert!(while_down.is_err());
    assert_eq!(once_back, Ok(()));
    Ok(())
}

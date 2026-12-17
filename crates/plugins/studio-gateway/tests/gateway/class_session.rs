use std::num::NonZeroU32;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_plugin::{Caller, Clock};
use studio_ports::fakes::InMemoryLabAccess;
use studio_ports::live_class::{LiveClassError, ModelUse};
use studio_ports::roster::PersonId;
use time::Duration;
use uuid::Uuid;

use crate::support::{Failure, Lab, TestResult, backend, lab_with_access, question, student};

fn tokens(count: u32) -> Result<NonZeroU32, Failure> {
    NonZeroU32::new(count).ok_or_else(|| "a cap must be above zero".into())
}

fn person(caller: &Caller) -> PersonId {
    PersonId::from_uuid(caller.user().as_uuid())
}

async fn class_in_session(session: Uuid) -> Result<Lab, Failure> {
    let labs = InMemoryLabAccess::new();
    labs.open_to_everyone("g09-sentiment", Uuid::now_v7());
    labs.run_session(session);
    lab_with_access(Arc::new(backend()?), Arc::new(labs)).await
}

async fn granted(lab: &Lab, caller: &Caller, token: &str) -> Result<Option<String>, Failure> {
    let mut greedy = question("Classify this review.");
    greedy["max_tokens"] = json!(1000);
    let reply = lab.ask(caller, &greedy, Some(token)).await?;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    Ok(reply.header("x-studio-max-tokens").map(str::to_owned))
}

#[tokio::test]
async fn a_raised_answer_length_applies_to_the_class_until_it_is_taken_back() -> TestResult {
    let session = Uuid::now_v7();
    let lab = class_in_session(session).await?;
    let ananya = student();
    let token = lab.mint(&ananya, "g09-sentiment").await?;

    let usual = granted(&lab, &ananya, &token).await?;
    lab.usage.set_answer_length(session, tokens(512)?).await?;
    let raised = granted(&lab, &ananya, &token).await?;
    lab.usage.restore_answer_length(session).await?;
    let restored = granted(&lab, &ananya, &token).await?;

    assert_eq!(usual.as_deref(), Some("128"));
    assert_eq!(raised.as_deref(), Some("512"));
    assert_eq!(restored.as_deref(), Some("128"));
    Ok(())
}

#[tokio::test]
async fn a_lowered_answer_length_applies_to_the_class() -> TestResult {
    let session = Uuid::now_v7();
    let lab = class_in_session(session).await?;
    let ananya = student();
    let token = lab.mint(&ananya, "g09-sentiment").await?;
    lab.usage.set_answer_length(session, tokens(32)?).await?;

    assert_eq!(granted(&lab, &ananya, &token).await?.as_deref(), Some("32"));
    Ok(())
}

#[tokio::test]
async fn a_class_answer_length_does_not_reach_students_outside_the_session() -> TestResult {
    let session = Uuid::now_v7();
    let labs = InMemoryLabAccess::new();
    labs.open_to_everyone("g09-sentiment", Uuid::now_v7());
    let lab = lab_with_access(Arc::new(backend()?), Arc::new(labs)).await?;
    let ananya = student();
    let token = lab.mint(&ananya, "g09-sentiment").await?;
    lab.usage.set_answer_length(session, tokens(512)?).await?;

    assert_eq!(
        granted(&lab, &ananya, &token).await?.as_deref(),
        Some("128")
    );
    Ok(())
}

#[tokio::test]
async fn a_persons_own_caps_win_over_the_class_answer_length() -> TestResult {
    let session = Uuid::now_v7();
    let lab = class_in_session(session).await?;
    let ananya = student();
    let saved = lab
        .call(
            &crate::support::admin(),
            Method::PUT,
            &format!("/api/gateway/people/{}", ananya.user().as_uuid()),
            Some(&json!({
                "caps": { "prompt_tokens": 512, "completion_tokens": 64 },
                "reason": "Exam adjustment",
            })),
        )
        .await?;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    let token = lab.mint(&ananya, "g09-sentiment").await?;
    lab.usage.set_answer_length(session, tokens(512)?).await?;

    assert_eq!(granted(&lab, &ananya, &token).await?.as_deref(), Some("64"));
    Ok(())
}

#[tokio::test]
async fn an_answer_length_above_the_gateway_maximum_is_refused() -> TestResult {
    let session = Uuid::now_v7();
    let lab = class_in_session(session).await?;

    let refused = lab
        .usage
        .set_answer_length(session, tokens(70_001)?)
        .await
        .err();

    assert!(matches!(refused, Some(LiveClassError::Refused(_))));
    Ok(())
}

#[tokio::test]
async fn usage_figures_count_the_usage_table_for_the_people_asked_about() -> TestResult {
    let session = Uuid::now_v7();
    let lab = class_in_session(session).await?;
    let (asked_twice, silent) = (student(), student());
    for _ in 0..2 {
        let reply = lab.ask(&asked_twice, &question("Hello"), None).await?;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    }
    lab.usage_rows(2).await?;
    let now = lab.clock.now();
    let since = now - Duration::hours(1);
    let people = [person(&asked_twice), person(&silent)];

    let report = lab.usage.usage(&people, session, since, now).await?;
    lab.clock.advance(Duration::minutes(30));
    let later = lab.clock.now();
    let afterwards = lab.usage.usage(&people, session, since, later).await?;

    assert_eq!(report.people[0].requests, 2);
    assert!(report.people[0].here);
    assert_eq!(report.people[1].requests, 0);
    assert!(!report.people[1].here);
    assert_eq!(afterwards.people[0].requests, 2);
    assert!(!afterwards.people[0].here);
    assert_eq!(report.waiting, 0);
    assert_eq!(report.usual_answer_tokens.get(), 128);
    assert_eq!(report.class_answer_tokens, None);
    Ok(())
}

#[tokio::test]
async fn a_student_with_an_open_lab_token_is_here_until_it_is_revoked() -> TestResult {
    let session = Uuid::now_v7();
    let lab = class_in_session(session).await?;
    let ananya = student();
    lab.mint(&ananya, "g09-sentiment").await?;
    lab.clock.advance(Duration::hours(1));
    let now = lab.clock.now();
    let people = [person(&ananya)];

    let holding = lab
        .usage
        .usage(&people, session, now - Duration::hours(2), now)
        .await?;
    let listed = lab
        .call(&ananya, Method::GET, "/api/gateway/tokens", None)
        .await?
        .json()?;
    let id = listed["tokens"][0]["id"].as_str().unwrap_or_default();
    let revoked = lab
        .call(
            &ananya,
            Method::DELETE,
            &format!("/api/gateway/tokens/{id}"),
            None,
        )
        .await?;
    let released = lab
        .usage
        .usage(&people, session, now - Duration::hours(2), now)
        .await?;

    assert!(holding.people[0].here);
    assert_eq!(revoked.status, StatusCode::NO_CONTENT, "{}", revoked.text);
    assert!(!released.people[0].here);
    Ok(())
}

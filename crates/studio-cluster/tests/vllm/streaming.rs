use std::time::{Duration, Instant};

use futures::{StreamExt, TryStreamExt};
use studio_ports::inference::{
    CompletionRequest, Finish, FinishReason, InferenceBackend, InferenceError, Sampling,
    StreamEvent, Tier, Usage,
};
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::support::{Next, TestResult, chat_request, model, started};

const RECORDED_CHAT: &str = include_str!("fixtures/chat_stream.sse");

#[tokio::test]
async fn forwards_each_token_as_soon_as_the_router_sends_it() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    let (release, released) = mpsc::unbounded_channel();
    mock.next_answer(Next::Released(released));

    let mut answer = router
        .chat(Tier::Student, chat_request("student-chat", 64)?)
        .await?;
    for token in ["Ten", "sors"] {
        release.send(token.to_owned())?;
        let event = timeout(Duration::from_secs(1), answer.next()).await?;
        assert_eq!(event, Some(Ok(StreamEvent::Token(token.to_owned()))));
    }
    drop(release);
    let rest: Vec<StreamEvent> = answer.try_collect().await?;

    assert!(
        matches!(
            rest.as_slice(),
            [StreamEvent::Finished(Finish {
                reason: FinishReason::Stop,
                usage: Usage {
                    completion_tokens: 2,
                    ..
                },
            })]
        ),
        "{rest:?}"
    );
    Ok(())
}

#[tokio::test]
async fn dropping_the_stream_closes_the_upstream_answer_within_a_second() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    mock.pace_tokens(Duration::from_millis(100));

    let mut answer = router
        .chat(Tier::Student, chat_request("student-chat", 256)?)
        .await?;
    let first = answer.next().await;
    assert!(
        matches!(first, Some(Ok(StreamEvent::Token(_)))),
        "{first:?}"
    );
    drop(answer);

    timeout(Duration::from_secs(1), mock.answer_closed()).await?;
    Ok(())
}

#[tokio::test]
async fn consecutive_answers_reuse_one_connection_to_the_router() -> TestResult {
    let (mock, router) = started(|_| {}).await?;

    for _ in 0..3 {
        let events: Vec<StreamEvent> = router
            .chat(Tier::Student, chat_request("student-chat", 8)?)
            .await?
            .try_collect()
            .await?;
        assert!(
            matches!(events.last(), Some(StreamEvent::Finished(_))),
            "{events:?}"
        );
    }

    assert_eq!(mock.connections(), 1);
    Ok(())
}

#[tokio::test]
async fn reads_a_recorded_router_answer_delivered_in_arbitrary_pieces() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    mock.next_answer(Next::Replay(RECORDED_CHAT));

    let events: Vec<StreamEvent> = router
        .chat(Tier::Student, chat_request("student-chat", 6)?)
        .await?
        .try_collect()
        .await?;

    let expected: Vec<StreamEvent> = ["A", " tensor", " is", " a", " 3×3", " grid"]
        .into_iter()
        .map(|token| StreamEvent::Token(token.to_owned()))
        .chain([StreamEvent::Finished(Finish {
            reason: FinishReason::Length,
            usage: Usage {
                prompt_tokens: 17,
                completion_tokens: 6,
            },
        })])
        .collect();
    assert_eq!(events, expected);
    Ok(())
}

#[tokio::test]
async fn a_stream_that_breaks_part_way_is_reported_and_not_retried() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    mock.next_answer(Next::BreakAfterFirstToken);

    let events: Vec<Result<StreamEvent, InferenceError>> = router
        .chat(Tier::Student, chat_request("student-chat", 64)?)
        .await?
        .collect()
        .await;

    assert!(
        matches!(
            events.as_slice(),
            [
                Ok(StreamEvent::Token(_)),
                Err(InferenceError::Interrupted(_))
            ]
        ),
        "{events:?}"
    );
    assert_eq!(mock.requests_to("/chat/completions"), 1);
    Ok(())
}

#[tokio::test]
async fn a_router_that_goes_quiet_part_way_is_reported_after_the_idle_timeout() -> TestResult {
    let (mock, router) =
        started(|config| config.timeouts.idle = Duration::from_millis(300)).await?;
    mock.next_answer(Next::StallAfterFirstToken);
    let started_at = Instant::now();
    let request = CompletionRequest {
        model: model("researcher-chat")?,
        prompt: "def add(a, b):".to_owned(),
        max_tokens: 32.try_into()?,
        sampling: Sampling::default(),
        user: None,
    };

    let events: Vec<Result<StreamEvent, InferenceError>> = router
        .complete(Tier::Researcher, request)
        .await?
        .collect()
        .await;

    assert!(
        matches!(
            events.as_slice(),
            [
                Ok(StreamEvent::Token(_)),
                Err(InferenceError::Interrupted(_))
            ]
        ),
        "{events:?}"
    );
    assert!(started_at.elapsed() < Duration::from_secs(2));
    Ok(())
}

#[tokio::test]
async fn a_first_token_slower_than_the_gap_but_inside_the_first_token_wait_arrives() -> TestResult {
    let (mock, router) = started(|config| {
        config.timeouts.first_token = Duration::from_secs(5);
        config.timeouts.idle = Duration::from_millis(200);
    })
    .await?;
    mock.next_answer(Next::HoldFirstToken(Duration::from_millis(800)));

    let events: Vec<StreamEvent> = router
        .chat(Tier::Student, chat_request("student-chat", 4)?)
        .await?
        .try_collect()
        .await?;

    assert!(
        matches!(events.last(), Some(StreamEvent::Finished(_))),
        "{events:?}"
    );
    Ok(())
}

#[tokio::test]
async fn an_answer_that_never_starts_is_given_up_after_the_first_token_wait() -> TestResult {
    let (mock, router) = started(|config| {
        config.timeouts.first_token = Duration::from_millis(400);
        config.timeouts.idle = Duration::from_millis(100);
    })
    .await?;
    mock.next_answer(Next::HoldFirstToken(Duration::from_secs(5)));
    let started_at = Instant::now();

    let events: Vec<Result<StreamEvent, InferenceError>> = router
        .chat(Tier::Student, chat_request("student-chat", 4)?)
        .await?
        .collect()
        .await;

    assert!(
        matches!(
            events.as_slice(),
            [Err(InferenceError::Interrupted(detail))] if detail.contains("started no answer within")
        ),
        "{events:?}"
    );
    assert!(started_at.elapsed() >= Duration::from_millis(400));
    assert!(started_at.elapsed() < Duration::from_secs(2));
    Ok(())
}

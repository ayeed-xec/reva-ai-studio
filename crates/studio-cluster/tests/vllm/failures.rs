use std::net::TcpListener;
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use studio_cluster::vllm::VllmRouter;
use studio_ports::inference::{EmbeddingRequest, InferenceBackend, InferenceError, Tier};
use studio_ports::value::SecretText;
use url::Url;

use crate::support::{MockRouter, Next, TestResult, chat_request, config, model, started, tiers};

fn free_port() -> TestResult<u16> {
    Ok(TcpListener::bind("localhost:0")?.local_addr()?.port())
}

fn embedding_request(model_name: &str) -> TestResult<EmbeddingRequest> {
    Ok(EmbeddingRequest {
        model: model(model_name)?,
        inputs: vec!["A notebook keeps code and results together.".to_owned()],
        user: None,
    })
}

#[tokio::test]
async fn retries_once_when_the_first_connection_is_refused() -> TestResult {
    let port = free_port()?;
    let router = VllmRouter::new(
        reqwest::Client::new(),
        config(&format!("http://localhost:{port}"))?,
    )?;
    let serving = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        MockRouter::start_on(port, tiers()).await
    });

    let models = router.models(Tier::Student).await?;
    let mock = serving.await??;

    assert_eq!(models.len(), 2);
    assert_eq!(mock.requests_to("/models"), 1);
    Ok(())
}

#[tokio::test]
async fn gives_up_when_the_retry_is_refused_as_well() -> TestResult {
    let port = free_port()?;
    let router = VllmRouter::new(
        reqwest::Client::new(),
        config(&format!("http://localhost:{port}"))?,
    )?;
    let started_at = Instant::now();

    let refused = router.models(Tier::Student).await;

    assert!(
        matches!(&refused, Err(InferenceError::Unavailable(detail)) if detail.contains("cannot reach the student router")),
        "{refused:?}"
    );
    assert!(started_at.elapsed() >= Duration::from_millis(250));
    Ok(())
}

#[tokio::test]
async fn a_router_that_does_not_answer_in_time_is_reported_and_not_retried() -> TestResult {
    let (mock, router) =
        started(|config| config.timeouts.answer = Duration::from_millis(300)).await?;
    mock.next_answer(Next::HoldHeaders(Duration::from_secs(5)));
    let started_at = Instant::now();

    let refused = router
        .chat(Tier::Student, chat_request("student-chat", 8)?)
        .await;

    assert!(matches!(
        &refused,
        Err(InferenceError::Unavailable(detail)) if detail.contains("did not answer within")
    ));
    assert!(started_at.elapsed() < Duration::from_secs(2));
    assert_eq!(mock.requests_to("/chat/completions"), 1);
    Ok(())
}

#[tokio::test]
async fn a_server_error_is_reported_with_its_reason_and_not_retried() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    mock.next_answer(Next::Refuse(
        StatusCode::SERVICE_UNAVAILABLE,
        "no engine is ready",
    ));

    let refused = router
        .chat(Tier::Student, chat_request("student-chat", 8)?)
        .await;

    assert!(matches!(
        &refused,
        Err(InferenceError::Unavailable(detail))
            if detail.contains("503") && detail.contains("no engine is ready")
    ));
    assert_eq!(mock.requests_to("/chat/completions"), 1);
    Ok(())
}

#[tokio::test]
async fn a_request_the_router_refuses_carries_the_routers_reason() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    mock.next_answer(Next::Refuse(
        StatusCode::BAD_REQUEST,
        "max_tokens is larger than the context window",
    ));

    let refused = router
        .chat(Tier::Researcher, chat_request("researcher-chat", 8)?)
        .await;

    assert!(matches!(
        &refused,
        Err(InferenceError::Rejected(detail))
            if detail == "max_tokens is larger than the context window"
    ));
    Ok(())
}

#[tokio::test]
async fn a_refused_key_is_reported_as_a_configuration_problem_without_the_key() -> TestResult {
    let (_mock, router) = started(|config| {
        config.student.key = SecretText::new("revoked-fixture-key");
    })
    .await?;

    let refused = router.models(Tier::Student).await;

    assert!(
        matches!(&refused, Err(InferenceError::Unavailable(detail)) if detail.contains("refused REVA AI Studio's key")),
        "{refused:?}"
    );
    assert!(!format!("{refused:?}").contains("revoked-fixture-key"));
    Ok(())
}

#[tokio::test]
async fn a_wrong_router_url_is_reported_as_a_configuration_problem() -> TestResult {
    let mock = MockRouter::start(tiers()).await?;
    let mut config = config(mock.base())?;
    config.researcher.base_url = Url::parse(&format!("{}/research/v1", mock.base()))?;
    let router = VllmRouter::new(reqwest::Client::new(), config)?;

    let refused = router.models(Tier::Researcher).await;

    assert!(
        matches!(&refused, Err(InferenceError::Unavailable(detail)) if detail.contains("check the researcher router URL")),
        "{refused:?}"
    );
    Ok(())
}

#[tokio::test]
async fn embeddings_not_yet_published_on_a_tier_are_reported_as_unavailable_there() -> TestResult {
    let [(student_name, mut student), researcher] = tiers();
    student.embeddings_published = false;
    let mock = MockRouter::start([(student_name, student), researcher]).await?;
    let router = VllmRouter::new(reqwest::Client::new(), config(mock.base())?)?;

    let refused = router
        .embed(Tier::Student, embedding_request("student-embed")?)
        .await;
    let elsewhere = router
        .embed(Tier::Researcher, embedding_request("researcher-embed")?)
        .await?;

    assert_eq!(
        refused,
        Err(InferenceError::Rejected(
            "embeddings are not available on the student tier yet".to_owned()
        ))
    );
    assert_eq!(elsewhere.vectors.len(), 1);
    Ok(())
}

#[tokio::test]
async fn an_embedding_model_the_tier_does_not_serve_is_reported_missing() -> TestResult {
    let (_mock, router) = started(|_| {}).await?;

    let refused = router
        .embed(Tier::Researcher, embedding_request("retired-embed")?)
        .await;

    assert_eq!(
        refused,
        Err(InferenceError::ModelNotFound(model("retired-embed")?))
    );
    Ok(())
}

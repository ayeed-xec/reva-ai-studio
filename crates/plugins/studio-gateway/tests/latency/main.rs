use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use studio_ports::inference::{
    ChatMessage, ChatRequest, InferenceBackend, ModelId, Role, Thinking, Tier,
};
use tokio::time::Instant;

use crate::support::{MODEL, TestResult, backend, chat, lab_with, question, student, words};

#[allow(dead_code)]
#[path = "../gateway/support.rs"]
mod support;

#[tokio::test]
async fn adds_under_twenty_milliseconds_before_the_first_token() -> TestResult {
    let inference = Arc::new(backend()?.with_reply(words(4)));
    let lab = lab_with(inference.clone()).await?;
    let direct = ChatRequest {
        model: ModelId::new(MODEL)?,
        messages: vec![ChatMessage {
            role: Role::User,
            content: "Hello".to_owned(),
            images: Vec::new(),
        }],
        max_tokens: NonZeroU32::new(16).ok_or("max must be positive")?,
        thinking: Thinking::ModelDefault,
        user: None,
    };
    for _ in 0..20 {
        lab.ask(&student(), &question("Warm the path"), None)
            .await?;
    }

    let mut overheads = Vec::new();
    for _ in 0..200 {
        let started = Instant::now();
        let mut tokens = inference.chat(Tier::Student, direct.clone()).await?;
        let first = tokens.next().await;
        let baseline = started.elapsed();
        assert!(first.is_some_and(|event| event.is_ok()));
        while tokens.next().await.is_some() {}

        let started = Instant::now();
        let response = lab
            .open(chat(&student(), &question("Hello"), None)?)
            .await?;
        let mut body = response.into_body().into_data_stream();
        let first = body.next().await;
        overheads.push(started.elapsed().saturating_sub(baseline));
        assert!(first.is_some_and(|frame| frame.is_ok()));
        while body.next().await.is_some() {}
    }
    overheads.sort();

    let p95 = overheads[(overheads.len() * 95).div_ceil(100) - 1];
    assert!(p95 < Duration::from_millis(20), "p95 overhead was {p95:?}");
    Ok(())
}

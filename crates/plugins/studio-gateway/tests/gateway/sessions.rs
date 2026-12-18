use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_ports::inference::{ModelId, Tier};
use uuid::Uuid;

use crate::metering_sources::chat_page;
use crate::support::{TestResult, both_tiers, lab_with, question, student};
use crate::vllm::{MockRouter, started};

const CHAT: &str = "/api/gateway/v1/chat/completions";
const EMBEDDINGS: &str = "/api/gateway/v1/embeddings";
const EMBED: &str = "class-embed";

#[tokio::test]
async fn every_way_of_asking_tells_the_model_service_who_asked() -> TestResult {
    let backend = Arc::new(
        both_tiers()?
            .with_embedding_model(Tier::Student, ModelId::new(EMBED)?)
            .with_reply(["One", " two"]),
    );
    let lab = lab_with(backend.clone()).await?;
    let ananya = lab.enrolled_student().await?;
    let tool = json!({ "type": "function", "function": { "name": "bash" } });

    let playground = lab.ask(&ananya, &question("Explain recall"), None).await?;
    let token = lab.mint(&ananya, "g09-class").await?;
    let in_lab = lab
        .ask(&ananya, &question("Explain precision"), Some(&token))
        .await?;
    let secret = lab.key_secret(&ananya).await?;
    let by_key = lab
        .with_key(
            &secret,
            Method::POST,
            CHAT,
            Some(&question("From my laptop")),
        )
        .await?;
    let mut with_tools = question("Run the tests");
    with_tools["tools"] = json!([tool]);
    let agent = lab
        .with_key(&secret, Method::POST, CHAT, Some(&with_tools))
        .await?;
    let embedded = lab
        .call(
            &ananya,
            Method::POST,
            EMBEDDINGS,
            Some(&json!({ "model": EMBED, "input": ["a sentence to embed"] })),
        )
        .await?;
    chat_page(&lab, ananya.user().as_uuid(), "From the chat page", 64).await?;

    for reply in [&playground, &in_lab, &by_key, &agent, &embedded] {
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    }
    let asker = Some(ananya.user().as_uuid());
    let chats: Vec<Option<Uuid>> = backend.chats().iter().map(|chat| chat.user).collect();
    let tool_chats: Vec<Option<Uuid>> = backend.tool_chats().iter().map(|chat| chat.user).collect();
    let embeddings: Vec<Option<Uuid>> = backend.embeddings().iter().map(|ask| ask.user).collect();
    assert_eq!(chats, [asker; 4]);
    assert_eq!(tool_chats, [asker]);
    assert_eq!(embeddings, [asker]);
    Ok(())
}

fn session_keys(mock: &MockRouter) -> Vec<String> {
    mock.seen()
        .into_iter()
        .filter(|seen| seen.path.ends_with("/chat/completions"))
        .filter_map(|seen| seen.user_id)
        .collect()
}

#[tokio::test]
async fn the_router_sees_the_same_session_for_one_person_and_another_for_the_next() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    let lab = lab_with(Arc::new(router)).await?;
    let asha = student();
    let ravi = student();

    for caller in [&asha, &asha, &ravi, &ravi] {
        let reply = lab
            .ask(caller, &question("What is a tensor?"), None)
            .await?;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    }

    let keys = session_keys(&mock);
    assert_eq!(keys.len(), 4, "{keys:?}");
    assert_eq!(keys[0], keys[1]);
    assert_eq!(keys[2], keys[3]);
    assert_ne!(keys[0], keys[2]);
    for (key, caller) in [(&keys[0], &asha), (&keys[2], &ravi)] {
        let id = caller.user().as_uuid();
        assert!(!key.contains(&id.simple().to_string()), "{key}");
        assert!(!key.contains(&id.to_string()), "{key}");
    }
    Ok(())
}

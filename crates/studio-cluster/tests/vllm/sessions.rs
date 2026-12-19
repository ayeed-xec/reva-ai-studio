use futures::TryStreamExt;
use studio_ports::inference::{
    ChatMessage, CompletionRequest, EmbeddingRequest, InferenceBackend, Role, Sampling, Thinking,
    Tier, ToolChatMessage, ToolChatRequest,
};
use uuid::Uuid;

use crate::support::{MockRouter, TestResult, chat_request, model, started};

async fn ask_as(router: &impl InferenceBackend, user: Option<Uuid>) -> TestResult {
    let mut request = chat_request("student-chat", 4)?;
    request.user = user;
    router
        .chat(Tier::Student, request)
        .await?
        .try_collect::<Vec<_>>()
        .await?;
    Ok(())
}

fn sent_ids(mock: &MockRouter, suffix: &str) -> Vec<Option<String>> {
    mock.seen()
        .into_iter()
        .filter(|seen| seen.path.ends_with(suffix))
        .map(|seen| seen.user_id)
        .collect()
}

#[tokio::test]
async fn each_person_gets_one_stable_session_key_that_is_not_their_id() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    let asha = Uuid::now_v7();
    let ravi = Uuid::now_v7();

    ask_as(&router, Some(asha)).await?;
    ask_as(&router, Some(ravi)).await?;
    ask_as(&router, Some(asha)).await?;
    ask_as(&router, None).await?;

    let sent = sent_ids(&mock, "/chat/completions");
    let [Some(first), Some(other), Some(again), None] = sent.as_slice() else {
        return Err(format!("unexpected X-User-Id headers: {sent:?}").into());
    };
    assert_eq!(first, again);
    assert_ne!(first, other);
    for key in [first, other] {
        assert_eq!(key.len(), 32, "{key}");
        assert!(key.chars().all(|c| c.is_ascii_hexdigit()), "{key}");
        assert!(!key.contains(&asha.simple().to_string()), "{key}");
        assert!(!key.contains(&ravi.simple().to_string()), "{key}");
    }
    Ok(())
}

#[tokio::test]
async fn the_session_key_goes_with_tool_chats_completions_and_embeddings() -> TestResult {
    let (mock, router) = started(|_| {}).await?;
    let person = Some(Uuid::now_v7());

    ask_as(&router, person).await?;
    router
        .chat_with_tools(
            Tier::Student,
            ToolChatRequest {
                model: model("student-chat")?,
                messages: vec![ToolChatMessage::Text(ChatMessage {
                    role: Role::User,
                    content: "Hello".to_owned(),
                    images: Vec::new(),
                })],
                max_tokens: 4.try_into()?,
                thinking: Thinking::ModelDefault,
                tools: Vec::new(),
                tool_choice: None,
                parallel_tool_calls: None,
                sampling: Sampling::default(),
                user: person,
            },
        )
        .await?
        .try_collect::<Vec<_>>()
        .await?;
    router
        .complete(
            Tier::Researcher,
            CompletionRequest {
                model: model("researcher-chat")?,
                prompt: "def add(a, b):".to_owned(),
                max_tokens: 4.try_into()?,
                sampling: Sampling::default(),
                user: person,
            },
        )
        .await?
        .try_collect::<Vec<_>>()
        .await?;
    router
        .embed(
            Tier::Student,
            EmbeddingRequest {
                model: model("student-embed")?,
                inputs: vec!["a passage".to_owned()],
                user: person,
            },
        )
        .await?;
    router.models(Tier::Student).await?;

    let chats = sent_ids(&mock, "/chat/completions");
    let completions = sent_ids(&mock, "/v1/completions");
    let embeddings = sent_ids(&mock, "/embeddings");
    let listings = sent_ids(&mock, "/models");
    assert_eq!(chats.len(), 2);
    assert!(chats[0].is_some());
    assert_eq!(chats[0], chats[1]);
    assert_eq!(completions, [chats[0].clone()]);
    assert_eq!(embeddings, [chats[0].clone()]);
    assert_eq!(listings, [None]);
    Ok(())
}

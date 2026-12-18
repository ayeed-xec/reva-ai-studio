mod answers;
mod frames;
mod mock;

use std::time::Duration;

use studio_cluster::vllm::{RouterConfig, RouterTimeouts, TierRoute, VllmRouter};
use studio_ports::inference::{ChatMessage, ChatRequest, ModelId, Role, Thinking};
use studio_ports::value::SecretText;
use url::Url;

pub use self::mock::{MissingModel, MockRouter, MockTier, Next, Seen};

pub type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub const STUDENT_KEY: &str = "student-fixture-key";
pub const RESEARCHER_KEY: &str = "researcher-fixture-key";

pub fn tiers() -> [(&'static str, MockTier); 2] {
    [
        (
            "student",
            MockTier {
                key: STUDENT_KEY,
                chat_models: vec!["student-chat"],
                embedding_models: vec!["student-embed"],
                embeddings_published: true,
                missing_model: MissingModel::EngineNotFound,
            },
        ),
        (
            "researcher",
            MockTier {
                key: RESEARCHER_KEY,
                chat_models: vec!["researcher-chat"],
                embedding_models: vec!["researcher-embed"],
                embeddings_published: true,
                missing_model: MissingModel::RouterBadRequest,
            },
        ),
    ]
}

pub async fn started(
    adjust: impl FnOnce(&mut RouterConfig),
) -> TestResult<(MockRouter, VllmRouter)> {
    let mock = MockRouter::start(tiers()).await?;
    let mut config = config(mock.base())?;
    adjust(&mut config);
    let router = VllmRouter::new(reqwest::Client::new(), config)?;
    Ok((mock, router))
}

pub fn config(base: &str) -> TestResult<RouterConfig> {
    let route = |tier: &str, key: &str| -> TestResult<TierRoute> {
        Ok(TierRoute {
            base_url: Url::parse(&format!("{base}/{tier}/v1"))?,
            key: SecretText::new(key),
            embedding_models: vec![model(&format!("{tier}-embed"))?],
            vision_models: Vec::new(),
        })
    };
    Ok(RouterConfig {
        student: route("student", STUDENT_KEY)?,
        researcher: route("researcher", RESEARCHER_KEY)?,
        timeouts: RouterTimeouts {
            answer: Duration::from_secs(2),
            first_token: Duration::from_secs(2),
            idle: Duration::from_secs(2),
        },
    })
}

pub fn model(name: &str) -> TestResult<ModelId> {
    Ok(ModelId::new(name)?)
}

pub fn chat_request(model_name: &str, max_tokens: u32) -> TestResult<ChatRequest> {
    Ok(ChatRequest {
        model: model(model_name)?,
        messages: vec![ChatMessage {
            role: Role::User,
            content: "What is a tensor?".to_owned(),
            images: Vec::new(),
        }],
        max_tokens: max_tokens.try_into()?,
        thinking: Thinking::ModelDefault,
        user: None,
    })
}

use std::sync::Arc;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use studio_auth::persona::Persona;
use studio_cluster::vllm::VllmRouter;
use studio_plugin::Caller;
use studio_ports::inference::ModelId;
use tokio::time::Instant;

use crate::support::{
    Failure, Lab, Reply, TestResult, admin, lab_with, queue_wait_ms, request, researcher, student,
};
use crate::vllm::{MissingModel, MockRouter, MockTier, Next, RESEARCHER_KEY, STUDENT_KEY, config};

const EMBED: &str = "bge-small-en-v1.5";
const CLASS_CHAT: &str = "student-chat";
const RESEARCH_CHAT: &str = "researcher-chat";
const EMBEDDINGS: &str = "/api/gateway/v1/embeddings";
const MODELS: &str = "/api/gateway/v1/models";
const STUDENT_PATH: &str = "/student/v1/embeddings";
const RESEARCHER_PATH: &str = "/researcher/v1/embeddings";

struct Cluster {
    lab: Lab,
    router: MockRouter,
}

async fn cluster() -> Result<Cluster, Failure> {
    let tier = |key, chat| MockTier {
        key,
        chat_models: vec![chat],
        embedding_models: vec![EMBED],
        embeddings_published: true,
        missing_model: MissingModel::EngineNotFound,
    };
    let router = MockRouter::start([
        ("student", tier(STUDENT_KEY, CLASS_CHAT)),
        ("researcher", tier(RESEARCHER_KEY, RESEARCH_CHAT)),
    ])
    .await?;
    let mut config = config(router.base())?;
    config.student.embedding_models = vec![ModelId::new(EMBED)?];
    config.researcher.embedding_models = vec![ModelId::new(EMBED)?];
    let backend = VllmRouter::new(reqwest::Client::new(), config)?;
    let lab = lab_with(Arc::new(backend)).await?;
    Ok(Cluster { lab, router })
}

fn embedding(input: Value) -> Value {
    let mut body = json!({ "model": EMBED });
    body["input"] = input;
    body
}

fn vectors(reply: &Reply) -> Result<Vec<Value>, Failure> {
    Ok(reply.json()?["data"]
        .as_array()
        .cloned()
        .ok_or_else(|| format!("no data in {}", reply.text))?)
}

fn listed(reply: &Reply) -> Result<Vec<(String, String)>, Failure> {
    Ok(reply.json()?["data"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|card| {
            (
                card["id"].as_str().unwrap_or_default().to_owned(),
                card["kind"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect())
}

impl Cluster {
    async fn embed(
        &self,
        caller: &Caller,
        body: &Value,
        lab_token: Option<&str>,
    ) -> Result<Reply, Failure> {
        self.lab
            .send(request(
                caller,
                Method::POST,
                EMBEDDINGS,
                Some(body),
                lab_token,
            )?)
            .await
    }

    fn tier_calls(&self) -> (usize, usize) {
        (
            self.router.requests_to(STUDENT_PATH),
            self.router.requests_to(RESEARCHER_PATH),
        )
    }

    async fn switch(&self, model: &str, on: bool) -> Result<Reply, Failure> {
        self.lab
            .call(
                &admin(),
                Method::PUT,
                &format!("/api/gateway/model-availability/{model}"),
                Some(&json!({ "on": on })),
            )
            .await
    }

    async fn rows(&self, expected: usize) -> Result<Vec<EmbeddingRow>, Failure> {
        let started = Instant::now();
        loop {
            let rows: Vec<EmbeddingRow> = sqlx::query_as(
                "SELECT lab_id, priority::text AS priority, outcome::text AS outcome,
                        prompt_tokens, completion_tokens, granted_completion_tokens
                 FROM gateway_usage WHERE kind = 'embedding' ORDER BY created_at, id",
            )
            .fetch_all(self.lab.state.db.pool())
            .await?;
            if rows.len() >= expected || started.elapsed() > Duration::from_secs(5) {
                return Ok(rows);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct EmbeddingRow {
    lab_id: Option<String>,
    priority: String,
    outcome: String,
    prompt_tokens: i32,
    completion_tokens: i32,
    granted_completion_tokens: Option<i32>,
}

#[tokio::test]
async fn a_signed_in_student_gets_one_vector_per_text_in_order_from_the_class_router() -> TestResult
{
    let cluster = cluster().await?;

    let reply = cluster
        .embed(
            &student(),
            &embedding(json!(["a short passage", "four words in here"])),
            None,
        )
        .await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let body = reply.json()?;
    let data = vectors(&reply)?;
    assert_eq!(body["object"], "list");
    assert_eq!(body["model"], EMBED);
    assert_eq!(data.len(), 2);
    assert_eq!(data[0]["index"], 0);
    assert_eq!(data[0]["object"], "embedding");
    assert_eq!(data[0]["embedding"], json!([0.15, 0.5, 0.25, 0.125]));
    assert_eq!(data[1]["index"], 1);
    assert_eq!(data[1]["embedding"], json!([0.18, 0.5, 0.25, 0.125]));
    assert_eq!(
        body["usage"],
        json!({ "prompt_tokens": 7, "total_tokens": 7 })
    );
    assert!(reply.header("x-studio-queue-wait-ms").is_some());
    assert_eq!(cluster.tier_calls(), (1, 0));
    Ok(())
}

#[tokio::test]
async fn one_text_can_come_back_base64_encoded_as_the_openai_client_asks() -> TestResult {
    let cluster = cluster().await?;
    let mut body = embedding(json!("hello world"));
    body["encoding_format"] = json!("base64");

    let reply = cluster.embed(&student(), &body, None).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let data = vectors(&reply)?;
    let encoded = data[0]["embedding"]
        .as_str()
        .ok_or_else(|| format!("not base64: {}", reply.text))?;
    let bytes = STANDARD.decode(encoded)?;
    let values: Vec<f32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| f32::from_le_bytes(*chunk))
        .collect();
    assert_eq!(values, [0.11, 0.5, 0.25, 0.125]);
    Ok(())
}

#[tokio::test]
async fn the_role_decides_the_router_for_signed_in_callers() -> TestResult {
    let cluster = cluster().await?;

    let class = cluster
        .embed(&student(), &embedding(json!("a passage")), None)
        .await?;
    let research = cluster
        .embed(&researcher(), &embedding(json!("a passage")), None)
        .await?;

    assert_eq!(class.status, StatusCode::OK, "{}", class.text);
    assert_eq!(research.status, StatusCode::OK, "{}", research.text);
    assert_eq!(cluster.tier_calls(), (1, 1));
    Ok(())
}

#[tokio::test]
async fn access_keys_follow_their_owners_role() -> TestResult {
    let cluster = cluster().await?;
    let student_key = cluster
        .lab
        .key_secret(&cluster.lab.enrolled(Persona::Student).await?)
        .await?;
    let researcher_key = cluster
        .lab
        .key_secret(&cluster.lab.enrolled(Persona::Researcher).await?)
        .await?;
    let body = embedding(json!(["first", "second"]));

    let class = cluster
        .lab
        .with_key(&student_key, Method::POST, EMBEDDINGS, Some(&body))
        .await?;
    let after_class = cluster.tier_calls();
    let research = cluster
        .lab
        .with_key(&researcher_key, Method::POST, EMBEDDINGS, Some(&body))
        .await?;

    assert_eq!(class.status, StatusCode::OK, "{}", class.text);
    assert_eq!(research.status, StatusCode::OK, "{}", research.text);
    assert_eq!(vectors(&research)?.len(), 2);
    assert_eq!(after_class, (1, 0));
    assert_eq!(cluster.tier_calls(), (1, 1));
    Ok(())
}

#[tokio::test]
async fn a_lab_token_stays_on_the_class_router_and_is_metered_by_input_tokens() -> TestResult {
    let cluster = cluster().await?;
    let priya = researcher();
    let token = cluster.lab.mint(&priya, "g09-class").await?;

    let reply = cluster
        .embed(
            &priya,
            &embedding(json!(["three words here", "two words"])),
            Some(&token),
        )
        .await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    assert_eq!(cluster.tier_calls(), (1, 0));
    let rows = cluster.rows(1).await?;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].lab_id.as_deref(), Some("g09-class"));
    assert_eq!(rows[0].priority, "graded_work");
    assert_eq!(rows[0].outcome, "completed");
    assert_eq!(rows[0].prompt_tokens, 5);
    assert_eq!(rows[0].completion_tokens, 0);
    assert_eq!(rows[0].granted_completion_tokens, None);
    Ok(())
}

#[tokio::test]
async fn embeddings_share_the_per_person_limit_with_chat() -> TestResult {
    let cluster = cluster().await?;
    let ananya = student();
    cluster.router.next_answer(Next::StallAfterFirstToken);
    let chatting = cluster
        .lab
        .open(request(
            &ananya,
            Method::POST,
            "/api/gateway/v1/chat/completions",
            Some(&json!({
                "model": CLASS_CHAT,
                "messages": [{ "role": "user", "content": "Hi" }],
                "stream": true
            })),
            None,
        )?)
        .await?;

    let passage = embedding(json!("a passage"));
    let (waited, someone_else) = tokio::try_join!(cluster.embed(&ananya, &passage, None), async {
        cluster
            .lab
            .queue_shows(&["classes", "playground", "waiting"], 1)
            .await?;
        let someone_else = cluster
            .embed(&student(), &embedding(json!("a passage")), None)
            .await?;
        drop(chatting);
        Ok::<_, Failure>(someone_else)
    })?;

    assert_eq!(waited.status, StatusCode::OK, "{}", waited.text);
    assert!(queue_wait_ms(&waited.headers).is_some_and(|wait| wait > 0));
    assert_eq!(someone_else.status, StatusCode::OK, "{}", someone_else.text);
    assert_eq!(queue_wait_ms(&someone_else.headers), Some(0));
    Ok(())
}

#[tokio::test]
async fn too_many_texts_or_too_long_a_text_is_refused_in_plain_words() -> TestResult {
    let cluster = cluster().await?;
    let texts: Vec<String> = (0..257).map(|index| format!("text {index}")).collect();
    let long = "word ".repeat(7_000);

    let crowded = cluster
        .embed(&student(), &embedding(json!(texts)), None)
        .await?;
    let lengthy = cluster
        .embed(&student(), &embedding(json!(["fine", long])), None)
        .await?;
    let most = cluster
        .embed(&student(), &embedding(json!(vec!["ok"; 256])), None)
        .await?;

    assert_eq!(
        crowded.status,
        StatusCode::PAYLOAD_TOO_LARGE,
        "{}",
        crowded.text
    );
    assert_eq!(crowded.json()?["error"]["code"], "too_many_inputs");
    assert_eq!(
        crowded.json()?["error"]["message"],
        "You sent 257 texts in one request; the gateway embeds at most 256 at a time. Split them into batches of 256 or fewer."
    );
    assert_eq!(
        lengthy.status,
        StatusCode::PAYLOAD_TOO_LARGE,
        "{}",
        lengthy.text
    );
    assert_eq!(lengthy.json()?["error"]["code"], "input_too_long");
    assert_eq!(
        lengthy.json()?["error"]["message"],
        "Text number 2 is about 8750 tokens; each text can be at most 8192 tokens. Split long passages into smaller chunks."
    );
    assert_eq!(most.status, StatusCode::OK, "{}", most.text);
    assert_eq!(vectors(&most)?.len(), 256);
    assert_eq!(cluster.tier_calls(), (1, 0));
    Ok(())
}

#[tokio::test]
async fn token_ids_an_empty_list_a_chat_model_and_an_unknown_format_are_refused() -> TestResult {
    let cluster = cluster().await?;
    let mut unknown_format = embedding(json!("text"));
    unknown_format["encoding_format"] = json!("int8");
    let mut chat_model = embedding(json!("text"));
    chat_model["model"] = json!(CLASS_CHAT);

    let token_ids = cluster
        .embed(&student(), &embedding(json!([[101, 2023]])), None)
        .await?;
    let empty = cluster
        .embed(&student(), &embedding(json!([])), None)
        .await?;
    let format = cluster.embed(&student(), &unknown_format, None).await?;
    let chat = cluster.embed(&student(), &chat_model, None).await?;

    assert_eq!(
        token_ids.status,
        StatusCode::BAD_REQUEST,
        "{}",
        token_ids.text
    );
    assert!(
        token_ids.text.contains("Token ids are not accepted"),
        "{}",
        token_ids.text
    );
    assert_eq!(empty.status, StatusCode::BAD_REQUEST, "{}", empty.text);
    assert!(empty.text.contains("nothing to embed"), "{}", empty.text);
    assert_eq!(format.status, StatusCode::BAD_REQUEST, "{}", format.text);
    assert!(format.text.contains("base64"), "{}", format.text);
    assert_eq!(chat.status, StatusCode::BAD_REQUEST, "{}", chat.text);
    assert_eq!(chat.json()?["error"]["code"], "not_an_embedding_model");
    assert_eq!(cluster.tier_calls(), (0, 0));
    Ok(())
}

#[tokio::test]
async fn the_model_list_marks_embedding_models_after_the_chat_models() -> TestResult {
    let cluster = cluster().await?;

    let class = cluster
        .lab
        .call(&student(), Method::GET, MODELS, None)
        .await?;
    let research = cluster
        .lab
        .call(&researcher(), Method::GET, MODELS, None)
        .await?;
    let configured = cluster
        .lab
        .call(&admin(), Method::GET, "/api/gateway/models", None)
        .await?;

    let pair = |id: &str, kind: &str| (id.to_owned(), kind.to_owned());
    assert_eq!(
        listed(&class)?,
        [pair(CLASS_CHAT, "chat"), pair(EMBED, "embedding")]
    );
    assert_eq!(
        listed(&research)?,
        [
            pair(CLASS_CHAT, "chat"),
            pair(RESEARCH_CHAT, "chat"),
            pair(EMBED, "embedding")
        ]
    );
    assert_eq!(
        listed(&configured)?,
        [pair(CLASS_CHAT, "chat"), pair(EMBED, "embedding")]
    );
    Ok(())
}

#[tokio::test]
async fn an_administrator_turns_the_embedding_model_off_and_on_again() -> TestResult {
    let cluster = cluster().await?;
    let ananya = student();

    let turned_off = cluster.switch(EMBED, false).await?;
    let off_list = cluster
        .lab
        .call(
            &admin(),
            Method::GET,
            "/api/gateway/model-availability",
            None,
        )
        .await?;
    let while_off = cluster
        .embed(&ananya, &embedding(json!("a passage")), None)
        .await?;
    let models_while_off = cluster.lab.call(&ananya, Method::GET, MODELS, None).await?;
    let turned_on = cluster.switch(EMBED, true).await?;
    let again = cluster
        .embed(&ananya, &embedding(json!("a passage")), None)
        .await?;
    let not_allowed = cluster
        .lab
        .call(
            &ananya,
            Method::PUT,
            &format!("/api/gateway/model-availability/{EMBED}"),
            Some(&json!({ "on": false })),
        )
        .await?;

    assert_eq!(turned_off.status, StatusCode::OK, "{}", turned_off.text);
    assert_eq!(turned_off.json()?, json!({ "model": EMBED, "on": false }));
    assert_eq!(off_list.json()?["off"][0]["model"], EMBED);
    assert_eq!(
        while_off.status,
        StatusCode::FORBIDDEN,
        "{}",
        while_off.text
    );
    assert_eq!(
        while_off.json()?["error"]["message"],
        "An administrator has turned off bge-small-en-v1.5 for now. Choose another model from the model list."
    );
    assert_eq!(
        listed(&models_while_off)?,
        [(CLASS_CHAT.to_owned(), "chat".to_owned())]
    );
    assert_eq!(turned_on.json()?, json!({ "model": EMBED, "on": true }));
    assert_eq!(again.status, StatusCode::OK, "{}", again.text);
    assert_eq!(
        not_allowed.status,
        StatusCode::FORBIDDEN,
        "{}",
        not_allowed.text
    );
    assert_eq!(cluster.tier_calls(), (1, 0));
    Ok(())
}

#[tokio::test]
async fn a_chat_model_turned_off_is_refused_for_chat_too() -> TestResult {
    let cluster = cluster().await?;
    cluster.switch(CLASS_CHAT, false).await?;

    let reply = cluster
        .lab
        .ask(
            &student(),
            &json!({ "model": CLASS_CHAT, "messages": [{ "role": "user", "content": "Hi" }] }),
            None,
        )
        .await?;

    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.text);
    assert_eq!(reply.json()?["error"]["code"], "model_turned_off");
    Ok(())
}

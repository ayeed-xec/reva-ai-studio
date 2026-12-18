use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use studio_auth::persona::Persona::{Admin, Student};
use studio_chat::Chat;
use studio_people::People;
use studio_ports::fakes::{
    InMemoryBlobStore, InMemoryLabAccess, InMemoryRoster, ScriptedInference,
};
use studio_ports::inference::{ModelId, Role, Tier};

use crate::support::{Host, STUDENT_MODEL, TestResult, answer, host, request};

const SUMMARY: &str = "Facts: the student trains a CNN in train.py.";
const COMPLETIONS: &str = "/api/chat/completions";

struct Compacting {
    host: Host,
    inference: Arc<ScriptedInference>,
    student: String,
    admin: String,
}

async fn compacting(reply: &[&str]) -> Result<Compacting, Box<dyn std::error::Error>> {
    let inference = Arc::new(
        ScriptedInference::new()
            .with_chat_model(Tier::Student, ModelId::new(STUDENT_MODEL)?)
            .with_reply(reply.iter().copied()),
    );
    let gateway =
        studio_gateway::Gateway::new(inference.clone(), Arc::new(InMemoryLabAccess::new()));
    let meter = gateway.chat_meter();
    let host = host(vec![
        Box::new(Chat::new(
            inference.clone(),
            meter,
            Arc::new(InMemoryRoster::new()),
            Arc::new(InMemoryBlobStore::new()),
        )),
        Box::new(gateway),
        Box::new(People::new()),
    ])
    .await?;
    let admin = host.sign_in(Admin).await?;
    let student = host.sign_in(Student).await?;
    let saved = host
        .send_as(
            &admin,
            Method::PUT,
            "/api/settings/features/chat",
            Some(&json!({ "on": true, "policy": { "chat.compact_at_tokens": 8192 } })),
        )
        .await?;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    Ok(Compacting {
        host,
        inference,
        student,
        admin,
    })
}

fn exchanges(count: usize) -> Vec<Value> {
    (0..count)
        .flat_map(|turn| {
            [
                json!({ "role": "user", "content": format!("question {turn} {}", "q".repeat(4_000)) }),
                json!({ "role": "assistant", "content": format!("answer {turn} {}", "a".repeat(4_000)) }),
            ]
        })
        .collect()
}

fn asking(history: &[Value], question: &str) -> Vec<Value> {
    let mut messages = history.to_vec();
    messages.push(json!({ "role": "user", "content": question }));
    messages
}

impl Compacting {
    async fn saved_chat(&self) -> Result<String, Box<dyn std::error::Error>> {
        let started = self
            .host
            .send_as(
                &self.student,
                Method::POST,
                "/api/chat/conversations",
                Some(&json!({ "model": STUDENT_MODEL, "turns": [{
                    "model": STUDENT_MODEL,
                    "question": "question 0",
                    "answer": "answer 0",
                    "status": "complete",
                    "attachments": [],
                }] })),
            )
            .await?;
        assert_eq!(started.status, StatusCode::CREATED, "{}", started.text);
        Ok(started.json()?["id"]
            .as_str()
            .ok_or("the saved chat has no id")?
            .to_owned())
    }

    async fn ask(&self, body: &Value) -> Result<String, Box<dyn std::error::Error>> {
        let answer = self
            .host
            .send_as(&self.student, Method::POST, COMPLETIONS, Some(body))
            .await?;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
        assert!(answer.text.contains("event: done"), "{}", answer.text);
        Ok(answer.text)
    }

    async fn usage_rows(&self, expected: i64) -> Result<i64, Box<dyn std::error::Error>> {
        let started = Instant::now();
        loop {
            let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM gateway_usage")
                .fetch_one(self.host.pool())
                .await?;
            if rows >= expected || started.elapsed() > Duration::from_secs(5) {
                return Ok(rows);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

#[tokio::test]
async fn a_long_chat_is_summarized_once_and_the_summary_is_kept_counted_and_reused() -> TestResult {
    let chat = compacting(&["Facts:", " the student trains a CNN in train.py."]).await?;
    let id = chat.saved_chat().await?;
    let history = exchanges(10);

    let first = chat
        .ask(&json!({
            "model": STUDENT_MODEL,
            "conversation_id": id,
            "messages": asking(&history, "What should I try next?"),
        }))
        .await?;

    let compacted = first.find("event: compacted").ok_or("no compacted event")?;
    let token = first.find("event: token").ok_or("no answer token")?;
    assert!(compacted < token, "{first}");
    assert!(
        first.contains(&format!(r#""summary":"{SUMMARY}""#)),
        "{first}"
    );
    let chats = chat.inference.chats();
    assert_eq!(chats.len(), 2);
    let (summarizing, answering) = (&chats[0], &chats[1]);
    assert!(summarizing.messages[1].content.contains("question 0 "));
    assert!(
        !summarizing.messages[1]
            .content
            .contains("What should I try next?")
    );
    assert_eq!(answering.messages[0].role, Role::System);
    assert!(answering.messages[0].content.ends_with(SUMMARY));
    assert!(answering.messages.len() < 22);
    let last = answering.messages.last().ok_or("no question")?;
    assert_eq!(last.content, "What should I try next?");
    assert_eq!(chat.usage_rows(2).await?, 2);
    let summarized: u32 = first
        .split(r#""turns":"#)
        .nth(1)
        .and_then(|rest| rest.split([',', '}']).next())
        .ok_or("no turns in the compacted event")?
        .parse()?;
    assert!(summarized >= 9, "{first}");

    let saved = chat
        .host
        .send_as(
            &chat.student,
            Method::GET,
            &format!("/api/chat/conversations/{id}"),
            None,
        )
        .await?
        .json()?;
    assert_eq!(saved["compaction"]["summary"], SUMMARY);
    assert_eq!(saved["compaction"]["turns"], summarized);
    assert_eq!(saved["turns"].as_array().map(Vec::len), Some(1));

    let mut longer = asking(&history, "What should I try next?");
    longer.push(json!({ "role": "assistant", "content": "Try a smaller learning rate." }));
    let second = chat
        .ask(&json!({
            "model": STUDENT_MODEL,
            "conversation_id": id,
            "messages": asking(&longer, "Why smaller?"),
        }))
        .await?;

    assert!(!second.contains("event: compacted"), "{second}");
    let chats = chat.inference.chats();
    assert_eq!(chats.len(), 3);
    let again = &chats[2];
    assert!(again.messages[0].content.ends_with(SUMMARY));
    assert_eq!(again.messages[0].content, answering.messages[0].content);
    assert_eq!(
        again
            .messages
            .last()
            .map(|message| message.content.as_str()),
        Some("Why smaller?")
    );
    assert!(
        again
            .messages
            .iter()
            .all(|message| !message.content.starts_with("question 0 "))
    );
    Ok(())
}

#[tokio::test]
async fn a_chat_under_the_limit_is_sent_whole_and_never_summarized() -> TestResult {
    let chat = compacting(&["Fine."]).await?;
    let id = chat.saved_chat().await?;

    let reply = chat
        .ask(&json!({
            "model": STUDENT_MODEL,
            "conversation_id": id,
            "messages": asking(&exchanges(2), "And then?"),
        }))
        .await?;

    assert!(!reply.contains("event: compacted"), "{reply}");
    let chats = chat.inference.chats();
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].messages.len(), 6);
    Ok(())
}

#[tokio::test]
async fn when_no_summary_comes_back_the_answer_still_comes_without_the_oldest_turns() -> TestResult
{
    let chat = compacting(&[]).await?;
    let id = chat.saved_chat().await?;

    let reply = chat
        .ask(&json!({
            "model": STUDENT_MODEL,
            "conversation_id": id,
            "messages": asking(&exchanges(10), "Still there?"),
        }))
        .await?;

    assert!(!reply.contains("event: compacted"), "{reply}");
    let chats = chat.inference.chats();
    assert_eq!(chats.len(), 2);
    let answering = &chats[1];
    assert!(answering.messages.len() > 2 && answering.messages.len() < 21);
    assert!(!answering.messages[0].content.contains("summary"));
    assert_eq!(answering.messages[1].role, Role::User);
    assert_eq!(
        answering
            .messages
            .last()
            .map(|message| message.content.as_str()),
        Some("Still there?")
    );
    let saved = chat
        .host
        .send_as(
            &chat.student,
            Method::GET,
            &format!("/api/chat/conversations/{id}"),
            None,
        )
        .await?
        .json()?;
    assert!(saved.get("compaction").is_none(), "{saved}");
    Ok(())
}

#[tokio::test]
async fn a_long_chat_sent_with_an_access_key_reaches_the_model_unchanged() -> TestResult {
    let chat = compacting(&["Sure."]).await?;
    let me = chat
        .host
        .send_as(&chat.student, Method::GET, "/api/auth/me", None)
        .await?
        .json()?;
    let user = me["id"].as_str().ok_or("the student has no id")?;
    let caps = chat
        .host
        .send_as(
            &chat.admin,
            Method::PUT,
            &format!("/api/gateway/people/{user}"),
            Some(&json!({
                "caps": { "prompt_tokens": 60000, "completion_tokens": 256 },
                "reason": "A long coding session with opencode"
            })),
        )
        .await?;
    assert_eq!(caps.status, StatusCode::OK, "{}", caps.text);
    let created = chat
        .host
        .send_as(
            &chat.student,
            Method::POST,
            "/api/gateway/access-keys",
            Some(&json!({ "name": "opencode" })),
        )
        .await?;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    let secret = created.json()?["secret"]
        .as_str()
        .ok_or("the new key has no secret")?
        .to_owned();
    let messages = asking(&exchanges(10), "Refactor train.py");

    let mut sent = request(
        Method::POST,
        "/api/gateway/v1/chat/completions",
        None,
        Some(&json!({ "model": STUDENT_MODEL, "messages": messages })),
    )?;
    sent.headers_mut()
        .insert(header::AUTHORIZATION, format!("Bearer {secret}").parse()?);
    let reply = answer(&chat.host.app, sent).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    assert!(!reply.text.contains("compacted"), "{}", reply.text);
    let forwarded = chat.inference.chats();
    assert_eq!(forwarded.len(), 1);
    let sent: Vec<&str> = forwarded[0]
        .messages
        .iter()
        .map(|message| message.content.as_str())
        .collect();
    let asked: Vec<&str> = messages
        .iter()
        .filter_map(|message| message["content"].as_str())
        .collect();
    assert_eq!(sent, asked);
    Ok(())
}

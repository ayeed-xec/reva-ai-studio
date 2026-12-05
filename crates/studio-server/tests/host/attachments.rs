use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona::{Researcher, Student};

use crate::support::{STUDENT_MODEL, TeachingChat, TestResult, VISION_MODEL, teaching_chat_host};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

async fn attach(
    chat: &TeachingChat,
    cookie: &str,
    name: &str,
    bytes: &[u8],
) -> Result<Value, Box<dyn std::error::Error>> {
    let answer = chat
        .host
        .upload_as(
            cookie,
            &format!("/api/chat/attachments?name={name}"),
            bytes.to_vec(),
        )
        .await?;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    answer.json()
}

async fn ask_with(
    chat: &TeachingChat,
    cookie: &str,
    model: &str,
    ids: &[&Value],
) -> Result<crate::support::Answer, Box<dyn std::error::Error>> {
    let body = json!({
        "model": model,
        "messages": [{ "role": "user", "content": "Explain this.", "attachments": ids }],
    });
    chat.host
        .send_as(cookie, Method::POST, "/api/chat/completions", Some(&body))
        .await
}

#[tokio::test]
async fn an_attached_table_reaches_the_model_as_text() -> TestResult {
    let chat = teaching_chat_host().await?;
    let student = chat.host.sign_in(Student).await?;
    let table = attach(
        &chat,
        &student,
        "readings.txt",
        b"load,extension\n10,1\n20,2\n",
    )
    .await?;
    assert_eq!(table["kind"], "csv");
    assert_eq!(table["name"], "readings.txt");

    let answer = ask_with(&chat, &student, STUDENT_MODEL, &[&table["id"]]).await?;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    let sent = chat
        .inference
        .chats()
        .pop()
        .ok_or("no chat reached the model")?;
    let question = &sent.messages[1];
    assert!(
        question.content.starts_with("Explain this."),
        "{}",
        question.content
    );
    assert!(
        question.content.contains("| load | extension |"),
        "{}",
        question.content
    );
    assert_eq!(question.images, Vec::<String>::new());

    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE path = '/api/chat/attachments' AND status = 200",
    )
    .fetch_one(chat.host.pool())
    .await?;
    assert_eq!(audited, 1);
    Ok(())
}

#[tokio::test]
async fn images_go_only_to_a_vision_model() -> TestResult {
    let chat = teaching_chat_host().await?;
    let student = chat.host.sign_in(Student).await?;
    let image = attach(&chat, &student, "free-body.png", PNG).await?;
    assert_eq!(image["kind"], "png");
    assert_eq!(image["images"], 1);

    let answer = ask_with(&chat, &student, VISION_MODEL, &[&image["id"]]).await?;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    let sent = chat
        .inference
        .chats()
        .pop()
        .ok_or("no chat reached the model")?;
    assert_eq!(sent.messages[1].images.len(), 1);
    assert!(sent.messages[1].images[0].starts_with("data:image/png;base64,"));

    let answer = ask_with(&chat, &student, STUDENT_MODEL, &[&image["id"]]).await?;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    let sent = chat
        .inference
        .chats()
        .pop()
        .ok_or("no chat reached the model")?;
    assert_eq!(sent.messages[1].images, Vec::<String>::new());
    assert!(sent.messages[1].content.contains("cannot read images"));

    let models = chat
        .host
        .send_as(&student, Method::GET, "/api/chat/models", None)
        .await?
        .json()?;
    assert_eq!(
        models["models"],
        json!([
            { "id": STUDENT_MODEL, "tier": "student", "vision": false },
            { "id": VISION_MODEL, "tier": "student", "vision": true },
        ])
    );
    Ok(())
}

#[tokio::test]
async fn unsupported_files_are_refused_by_their_content() -> TestResult {
    let chat = teaching_chat_host().await?;
    let student = chat.host.sign_in(Student).await?;
    let answer = chat
        .host
        .upload_as(
            &student,
            "/api/chat/attachments?name=notes.pdf",
            b"MZ\x90\0\x03\0\0\0\x04\0".to_vec(),
        )
        .await?;
    assert_eq!(
        answer.status,
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "{}",
        answer.text
    );
    assert_eq!(answer.json()?["code"], "attachment_unsupported");
    Ok(())
}

#[tokio::test]
async fn nobody_can_send_someone_elses_attachment() -> TestResult {
    let chat = teaching_chat_host().await?;
    let student = chat.host.sign_in(Student).await?;
    let researcher = chat.host.sign_in(Researcher).await?;
    let table = attach(&chat, &student, "marks.csv", b"a,b\n1,2\n").await?;

    let answer = ask_with(&chat, &researcher, STUDENT_MODEL, &[&table["id"]]).await?;

    assert_eq!(answer.status, StatusCode::GONE, "{}", answer.text);
    assert_eq!(answer.json()?["code"], "attachment_expired");
    Ok(())
}

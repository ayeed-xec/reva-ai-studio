use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona::{Researcher, Student};

use crate::support::{STUDENT_MODEL, TestResult, teaching_chat_host};

fn turn(question: &str) -> Value {
    json!({
        "model": STUDENT_MODEL,
        "question": question,
        "answer": "Start from the definition.",
        "status": "complete",
        "attachments": [],
    })
}

#[tokio::test]
async fn a_student_keeps_their_chats_and_nobody_else_sees_them() -> TestResult {
    let chat = teaching_chat_host().await?;
    let student = chat.host.sign_in(Student).await?;
    let researcher = chat.host.sign_in(Researcher).await?;

    let started = chat
        .host
        .send_as(
            &student,
            Method::POST,
            "/api/chat/conversations",
            Some(&json!({ "model": STUDENT_MODEL, "turns": [turn("  What is\n a gradient?")] })),
        )
        .await?;
    assert_eq!(started.status, StatusCode::CREATED, "{}", started.text);
    let started = started.json()?;
    assert_eq!(started["title"], "What is a gradient?");
    let id = started["id"].as_str().ok_or("no id")?.to_owned();
    let path = format!("/api/chat/conversations/{id}");

    let saved = chat
        .host
        .send_as(
            &student,
            Method::PUT,
            &path,
            Some(&json!({
                "model": STUDENT_MODEL,
                "turns": [turn("What is a gradient?"), turn("And a derivative?")],
            })),
        )
        .await?;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    assert_eq!(saved.json()?["turns"][1]["question"], "And a derivative?");

    let list = chat
        .host
        .send_as(&student, Method::GET, "/api/chat/conversations", None)
        .await?
        .json()?;
    assert_eq!(list["conversations"].as_array().map(Vec::len), Some(1));
    assert_eq!(list["conversations"][0]["turns"], 2);
    assert_eq!(list["conversations"][0]["title"], "What is a gradient?");

    let theirs = chat
        .host
        .send_as(&researcher, Method::GET, &path, None)
        .await?;
    assert_eq!(theirs.status, StatusCode::NOT_FOUND, "{}", theirs.text);
    assert_eq!(theirs.json()?["code"], "conversation_not_found");
    let others = chat
        .host
        .send_as(&researcher, Method::GET, "/api/chat/conversations", None)
        .await?
        .json()?;
    assert_eq!(others["conversations"], json!([]));
    let overwrite = chat
        .host
        .send_as(
            &researcher,
            Method::PUT,
            &path,
            Some(&json!({ "model": STUDENT_MODEL, "turns": [turn("Mine now")] })),
        )
        .await?;
    assert_eq!(
        overwrite.status,
        StatusCode::NOT_FOUND,
        "{}",
        overwrite.text
    );
    let removal = chat
        .host
        .send_as(&researcher, Method::DELETE, &path, None)
        .await?;
    assert_eq!(removal.status, StatusCode::NOT_FOUND, "{}", removal.text);

    let read = chat
        .host
        .send_as(&student, Method::GET, &path, None)
        .await?;
    assert_eq!(read.status, StatusCode::OK, "{}", read.text);
    assert_eq!(read.json()?["turns"][0]["status"], "complete");

    let forgotten = chat
        .host
        .send_as(&student, Method::DELETE, &path, None)
        .await?;
    assert_eq!(
        forgotten.status,
        StatusCode::NO_CONTENT,
        "{}",
        forgotten.text
    );
    let gone = chat
        .host
        .send_as(&student, Method::GET, &path, None)
        .await?;
    assert_eq!(gone.status, StatusCode::NOT_FOUND, "{}", gone.text);
    Ok(())
}

#[tokio::test]
async fn an_empty_or_malformed_chat_is_refused() -> TestResult {
    let chat = teaching_chat_host().await?;
    let student = chat.host.sign_in(Student).await?;
    for body in [
        json!({ "model": STUDENT_MODEL, "turns": [] }),
        json!({ "model": " ", "turns": [turn("Hello")] }),
        json!({ "model": STUDENT_MODEL, "turns": [turn("   ")] }),
    ] {
        let refused = chat
            .host
            .send_as(
                &student,
                Method::POST,
                "/api/chat/conversations",
                Some(&body),
            )
            .await?;
        assert_eq!(
            refused.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            refused.text
        );
        assert_eq!(refused.json()?["code"], "invalid_conversation");
    }
    let many: Vec<Value> = (0..201).map(|n| turn(&format!("Question {n}"))).collect();
    let refused = chat
        .host
        .send_as(
            &student,
            Method::POST,
            "/api/chat/conversations",
            Some(&json!({ "model": STUDENT_MODEL, "turns": many })),
        )
        .await?;
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.text
    );
    Ok(())
}

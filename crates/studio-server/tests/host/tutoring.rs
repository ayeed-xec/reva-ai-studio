use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::persona::Persona::{Admin, Faculty, Researcher, Student};
use studio_ports::inference::{Role, Thinking};
use studio_ports::roster::{BatchId, PersonId, RosterEntry};
use uuid::Uuid;

use crate::support::{STUDENT_MODEL, TeachingChat, TestResult, teaching_chat_host};

const DIRECT: &str = "You are the REVA AI Studio assistant for faculty and researchers";

async fn ask(chat: &TeachingChat, cookie: &str) -> Result<String, Box<dyn std::error::Error>> {
    let body = json!({
        "model": STUDENT_MODEL,
        "messages": [{ "role": "user", "content": "What is a derivative?" }],
    });
    let answer = chat
        .host
        .send_as(cookie, Method::POST, "/api/chat/completions", Some(&body))
        .await?;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    let sent = chat
        .inference
        .chats()
        .pop()
        .ok_or("no chat reached the model")?;
    assert_eq!(sent.messages.len(), 2);
    assert_eq!(sent.thinking, Thinking::Off);
    assert_eq!(sent.messages[0].role, Role::System);
    assert_eq!(sent.messages[1].content, "What is a derivative?");
    Ok(sent.messages[0].content.clone())
}

#[tokio::test]
async fn chat_tutors_students_and_answers_staff_directly() -> TestResult {
    let chat = teaching_chat_host().await?;

    let student = chat.host.sign_in(Student).await?;
    let prompt = ask(&chat, &student).await?;
    assert!(prompt.contains("Give a hint before any answer"), "{prompt}");
    assert!(
        prompt.contains("Never reveal lab solutions, hidden checks"),
        "{prompt}"
    );
    assert!(prompt.contains("```prediction block"), "{prompt}");
    assert!(prompt.contains("```key-idea block"), "{prompt}");

    for persona in [Faculty, Researcher, Admin] {
        let cookie = chat.host.sign_in(persona).await?;
        let prompt = ask(&chat, &cookie).await?;
        assert!(prompt.starts_with(DIRECT), "{persona:?}: {prompt}");
    }
    Ok(())
}

#[tokio::test]
async fn faculty_make_a_batch_tutor_strict_and_its_students_feel_it() -> TestResult {
    let chat = teaching_chat_host().await?;
    let batch = Uuid::now_v7();
    let path = format!("/api/chat/tutoring/batches/{batch}");
    let student = chat.host.sign_in(Student).await?;
    let faculty = chat.host.sign_in(Faculty).await?;
    let student_id: Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE display_name = 'Fixture Student'")
            .fetch_one(chat.host.pool())
            .await?;
    sqlx::query(
        "INSERT INTO role_assignments (id, user_id, role_id, scope, scope_id, source, created_at, updated_at) \
         SELECT gen_random_uuid(), users.id, roles.id, 'batch', $1, 'system', now(), now() \
         FROM users, roles WHERE users.display_name = 'Fixture Faculty' AND roles.key = 'batch_teacher'",
    )
    .bind(batch)
    .execute(chat.host.pool())
    .await?;
    chat.roster.enrol(
        BatchId::from_uuid(batch),
        RosterEntry {
            roll_number: "R23ME0101".to_owned(),
            display_name: "Fixture Student".to_owned(),
            email: "fixture.student@example.edu".to_owned(),
            person: Some(PersonId::from_uuid(student_id)),
        },
    );

    let read = chat
        .host
        .send_as(&student, Method::GET, &path, None)
        .await?;
    assert_eq!(
        read.json()?,
        json!({ "strictness": "standard", "can_set": false })
    );

    let refused = chat
        .host
        .send_as(
            &student,
            Method::PUT,
            &path,
            Some(&json!({ "strictness": "relaxed" })),
        )
        .await?;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
    assert_eq!(refused.json()?["code"], "not_teaching");

    let saved = chat
        .host
        .send_as(
            &faculty,
            Method::PUT,
            &path,
            Some(&json!({ "strictness": "strict" })),
        )
        .await?;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    assert_eq!(
        saved.json()?,
        json!({ "strictness": "strict", "can_set": true })
    );

    let prompt = ask(&chat, &student).await?;
    assert!(
        prompt.contains("never to give final answers or complete code"),
        "{prompt}"
    );
    Ok(())
}

#[tokio::test]
async fn chat_says_whether_it_tutors_or_answers_directly() -> TestResult {
    let chat = teaching_chat_host().await?;
    let student = chat.host.sign_in(Student).await?;
    let mode = chat
        .host
        .send_as(&student, Method::GET, "/api/chat/teaching", None)
        .await?;
    assert_eq!(mode.status, StatusCode::OK, "{}", mode.text);
    assert_eq!(
        mode.json()?,
        json!({ "mode": "tutor", "strictness": "standard" })
    );

    let researcher = chat.host.sign_in(Researcher).await?;
    let mode = chat
        .host
        .send_as(&researcher, Method::GET, "/api/chat/teaching", None)
        .await?;
    assert_eq!(
        mode.json()?,
        json!({ "mode": "direct", "strictness": null })
    );
    Ok(())
}

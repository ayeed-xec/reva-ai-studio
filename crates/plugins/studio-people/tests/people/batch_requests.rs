use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::persona::Persona::{Admin, Faculty, Student};

use crate::support::{Host, TestResult};

#[tokio::test]
async fn a_teacher_without_a_batch_asks_once_and_an_admin_closes_the_request() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let priya = host.sign_in(Faculty, "Priya Nair").await?;
    let diya = host.sign_in(Student, "Diya Patel").await?;

    let none = host
        .send(
            Some(&priya),
            Method::GET,
            "/api/people/batch-requests/mine",
            None,
        )
        .await?;
    assert_eq!(none.status, StatusCode::OK, "{}", none.text);
    assert_eq!(none.json()?["request"], json!(null));

    for _ in 0..2 {
        let asked = host
            .send(
                Some(&priya),
                Method::POST,
                "/api/people/batch-requests",
                Some(&json!({ "note": "I teach CS301 this term" })),
            )
            .await?;
        assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.text);
        assert_eq!(asked.json()?["request"]["state"], "pending");
    }

    let refused = host
        .send(
            Some(&diya),
            Method::GET,
            "/api/people/batch-requests/open",
            None,
        )
        .await?;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    let open = host
        .send(
            Some(&admin),
            Method::GET,
            "/api/people/batch-requests/open",
            None,
        )
        .await?
        .json()?;
    let requests = open["requests"].as_array().ok_or("no list")?;
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["person_name"], "Priya Nair");
    assert_eq!(requests[0]["note"], "I teach CS301 this term");
    let id = requests[0]["id"].as_str().ok_or("no id")?.to_owned();

    let closed = host
        .send(
            Some(&admin),
            Method::POST,
            &format!("/api/people/batch-requests/{id}/decide"),
            Some(&json!({ "added": true })),
        )
        .await?;
    assert_eq!(closed.status, StatusCode::OK, "{}", closed.text);
    assert_eq!(closed.json()?["requests"], json!([]));
    let again = host
        .send(
            Some(&admin),
            Method::POST,
            &format!("/api/people/batch-requests/{id}/decide"),
            Some(&json!({ "added": false })),
        )
        .await?;
    assert_eq!(again.status, StatusCode::NOT_FOUND);
    let mine = host
        .send(
            Some(&priya),
            Method::GET,
            "/api/people/batch-requests/mine",
            None,
        )
        .await?
        .json()?;
    assert_eq!(mine["request"], json!(null));
    let told = host.heard(&host.told).await?;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].recipient.as_uuid(), priya.user_id);
    assert_eq!(told[0].topic, "decisions.batch_join_added");
    assert_eq!(told[0].reference, id);
    Ok(())
}

#[tokio::test]
async fn a_student_in_no_batch_asks_to_join_and_one_in_a_batch_is_refused() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let diya = host.sign_in(Student, "Diya Patel").await?;
    let arjun = host.sign_in(Student, "Arjun Menon").await?;
    sqlx::query("UPDATE users SET email = 'arjun.menon@example.edu' WHERE id = $1")
        .bind(arjun.user_id)
        .execute(host.pool())
        .await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;
    host.send(
        Some(&admin),
        Method::POST,
        &format!("/api/people/cohorts/{batch}/roster"),
        Some(&crate::support::roster(&[(
            "R23CS0102",
            "Arjun Menon",
            "arjun.menon@example.edu",
        )])),
    )
    .await?;

    let alone = host
        .send(Some(&diya), Method::GET, "/api/people/me/batch", None)
        .await?;
    assert_eq!(alone.status, StatusCode::OK, "{}", alone.text);
    assert_eq!(alone.json()?["in_batch"], json!(false));
    let asked = host
        .send(
            Some(&diya),
            Method::POST,
            "/api/people/me/batch",
            Some(&json!({ "note": "My batch is missing" })),
        )
        .await?;
    assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.text);
    assert_eq!(asked.json()?["request"]["state"], "pending");

    let placed = host
        .send(Some(&arjun), Method::GET, "/api/people/me/batch", None)
        .await?;
    assert_eq!(placed.json()?["in_batch"], json!(true), "{}", placed.text);
    let refused = host
        .send(
            Some(&arjun),
            Method::POST,
            "/api/people/me/batch",
            Some(&json!({ "note": "again" })),
        )
        .await?;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.text);
    assert_eq!(refused.json()?["code"], "already_in_batch");
    Ok(())
}

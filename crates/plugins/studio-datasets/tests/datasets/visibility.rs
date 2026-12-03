use axum::http::{Method, StatusCode};
use serde_json::json;
use uuid::Uuid;

use crate::support::{TestResult, expect, private, shared, studio};

const ROWS: &[u8] = b"name,score\nasha,9\nravi,7\n";

#[tokio::test]
async fn a_private_dataset_is_seen_only_by_its_owner() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let classmate = studio.student().await?;
    let admin = studio.admin().await?;
    let (id, _) = studio
        .added(&owner, &[("marks.csv", ROWS)], &private("My marks"))
        .await?;

    assert_eq!(studio.visible_names(&owner).await?, ["My marks"]);
    assert_eq!(
        studio.visible_names(&classmate).await?,
        Vec::<String>::new()
    );
    assert_eq!(studio.visible_names(&admin).await?, Vec::<String>::new());
    let detail = studio
        .send(&classmate, Method::GET, &format!("/datasets/{id}"), None)
        .await?;
    expect(&detail, StatusCode::NOT_FOUND)?;
    Ok(())
}

#[tokio::test]
async fn a_shared_dataset_is_seen_by_everyone_who_signs_in() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let classmate = studio.student().await?;
    let researcher = studio.researcher().await?;
    studio
        .added(&owner, &[("marks.csv", ROWS)], &shared("Quiz marks"))
        .await?;

    assert_eq!(studio.visible_names(&classmate).await?, ["Quiz marks"]);
    assert_eq!(studio.visible_names(&researcher).await?, ["Quiz marks"]);
    Ok(())
}

#[tokio::test]
async fn a_reva_dataset_for_chosen_batches_is_seen_only_by_those_students() -> TestResult {
    let studio = studio().await?;
    let faculty = studio.faculty().await?;
    let in_batch = studio.student().await?;
    let other_batch = studio.student().await?;
    let batch = Uuid::now_v7();
    studio.enrol(batch, &in_batch);
    studio.enrol(Uuid::now_v7(), &other_batch);
    let mut details = shared("Week 3 images");
    details["kind"] = json!("reva");
    details["batch_ids"] = json!([batch]);
    studio
        .added(&faculty, &[("cat.png", b"\x89PNG fixture")], &details)
        .await?;
    let mut everyone = shared("Course glossary");
    everyone["kind"] = json!("reva");
    studio
        .added(
            &faculty,
            &[("glossary.jsonl", b"{\"term\":\"GPU\"}\n")],
            &everyone,
        )
        .await?;

    assert_eq!(
        studio.visible_names(&in_batch).await?,
        ["Course glossary", "Week 3 images"]
    );
    assert_eq!(
        studio.visible_names(&other_batch).await?,
        ["Course glossary"]
    );
    Ok(())
}

#[tokio::test]
async fn only_faculty_and_admins_add_reva_datasets() -> TestResult {
    let studio = studio().await?;
    let student = studio.student().await?;
    let mut details = shared("Official data");
    details["kind"] = json!("reva");

    let answer = studio.add(&student, &[("a.csv", ROWS)], &details).await?;

    expect(&answer, StatusCode::FORBIDDEN)?;
    assert!(
        answer.body["message"]
            .as_str()
            .is_some_and(|message| message.contains("Only faculty and admins"))
    );
    Ok(())
}

#[tokio::test]
async fn hiding_a_shared_dataset_removes_it_for_others_and_writes_an_audit_row() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let classmate = studio.student().await?;
    let faculty = studio.faculty().await?;
    let (id, _) = studio
        .added(&owner, &[("marks.csv", ROWS)], &shared("Quiz marks"))
        .await?;

    let hidden = studio
        .send(
            &faculty,
            Method::POST,
            &format!("/datasets/{id}/hide"),
            Some(&json!({ "reason": "Holds student names" })),
        )
        .await?;

    expect(&hidden, StatusCode::NO_CONTENT)?;
    assert_eq!(
        studio.visible_names(&classmate).await?,
        Vec::<String>::new()
    );
    assert_eq!(studio.visible_names(&owner).await?, ["Quiz marks"]);
    assert_eq!(studio.visible_names(&faculty).await?, ["Quiz marks"]);
    let audit: Vec<(String, String, Uuid)> = sqlx::query_as(
        "SELECT action, reason, actor_id FROM datasets_audit WHERE dataset_id = $1::uuid",
    )
    .bind(&id)
    .fetch_all(studio.pool())
    .await?;
    assert_eq!(
        audit,
        [(
            "hidden".to_owned(),
            "Holds student names".to_owned(),
            faculty.id
        )]
    );
    let detail = studio
        .send(&owner, Method::GET, &format!("/datasets/{id}"), None)
        .await?;
    assert_eq!(
        detail.body["dataset"]["hidden_reason"],
        "Holds student names"
    );
    assert_eq!(detail.body["history"][0]["action"], "hidden");

    let shown = studio
        .send(
            &faculty,
            Method::POST,
            &format!("/datasets/{id}/show"),
            Some(&json!({ "reason": "Names removed" })),
        )
        .await?;
    expect(&shown, StatusCode::NO_CONTENT)?;
    assert_eq!(studio.visible_names(&classmate).await?, ["Quiz marks"]);
    Ok(())
}

#[tokio::test]
async fn students_cannot_hide_and_private_datasets_cannot_be_hidden() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let faculty = studio.faculty().await?;
    let (shared_id, _) = studio
        .added(&owner, &[("marks.csv", ROWS)], &shared("Quiz marks"))
        .await?;
    let (private_id, _) = studio
        .added(&owner, &[("marks.csv", ROWS)], &private("Mine"))
        .await?;
    let reason = json!({ "reason": "Not suitable" });

    let by_student = studio
        .send(
            &owner,
            Method::POST,
            &format!("/datasets/{shared_id}/hide"),
            Some(&reason),
        )
        .await?;
    let private_hidden = studio
        .send(
            &faculty,
            Method::POST,
            &format!("/datasets/{private_id}/hide"),
            Some(&reason),
        )
        .await?;
    let without_reason = studio
        .send(
            &faculty,
            Method::POST,
            &format!("/datasets/{shared_id}/hide"),
            Some(&json!({ "reason": "  " })),
        )
        .await?;

    expect(&by_student, StatusCode::FORBIDDEN)?;
    expect(&private_hidden, StatusCode::NOT_FOUND)?;
    expect(&without_reason, StatusCode::UNPROCESSABLE_ENTITY)?;
    Ok(())
}

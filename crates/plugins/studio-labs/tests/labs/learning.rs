use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_ports::roster::{BatchId, PersonId};
use studio_ports::submissions::{Stage, StudentProgress};
use time::Duration;
use uuid::Uuid;

use crate::{Studio, TestResult, cohort, faculty, student, text};

#[tokio::test]
async fn a_student_sees_labs_once_they_open() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let lab = studio
        .create_lab(&author, "G21", "Kannada news classification", "class_model")
        .await?;
    studio.bundle(&author, &lab, 1).await?;
    let batch = cohort();
    let scheduled = studio
        .send(
            &author,
            Method::POST,
            &format!("/labs/{lab}/versions/1/assignments"),
            Some(json!({
                "cohort_id": batch,
                "class_slot_id": null,
                "opens_at": studio.at(1, 0)?,
                "due_at": studio.at(8, 0)?,
            })),
        )
        .await?;
    assert_eq!(scheduled.status, StatusCode::CREATED, "{}", scheduled.body);
    let learner = studio.student_of(&batch)?;

    let before = studio
        .send(&learner, Method::GET, "/assigned", None)
        .await?;
    studio.clock.advance(Duration::days(1));
    let after = studio
        .send(&learner, Method::GET, "/assigned", None)
        .await?;

    assert_eq!(before.body["labs"], json!([]));
    assert_eq!(after.body["labs"][0]["slug"], "G21");
    assert_eq!(after.body["labs"][0]["rung"], "class_model");
    assert_eq!(after.body["labs"][0]["assignment_id"], scheduled.body["id"]);
    assert_eq!(text(&after.body["labs"][0]["lab_id"]), lab);
    assert_eq!(text(&after.body["labs"][0]["cohort_id"]), batch);
    Ok(())
}

#[tokio::test]
async fn a_student_sees_the_batch_name_and_how_far_they_have_got() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let batch = cohort();
    studio.roster.name(
        BatchId::from_uuid(Uuid::parse_str(&batch)?),
        "Year 3 Batch 1",
    );
    let (first, second) = (
        studio
            .create_lab(&author, "G21", "Kannada news classification", "class_model")
            .await?,
        studio
            .create_lab(&author, "G22", "Sentiment of reviews", "class_model")
            .await?,
    );
    let mut assignments = Vec::new();
    for lab in [&first, &second] {
        studio.bundle(&author, lab, 1).await?;
        let published = studio.publish(&author, lab, &batch, None).await?;
        assignments.push(Uuid::parse_str(&text(&published.body["id"]))?);
    }
    let learner = studio.student_of(&batch)?;
    studio.submissions.record(StudentProgress {
        assignment: assignments[1],
        person: PersonId::from_uuid(learner.user().as_uuid()),
        stage: Stage::Graded,
        extended_to: Some(time::OffsetDateTime::from_unix_timestamp(1_893_844_800)?),
    });

    let listed = studio
        .send(&learner, Method::GET, "/assigned", None)
        .await?;
    let labs = studio.send(&author, Method::GET, "/labs", None).await?;

    assert_ne!(listed.body["labs"][0]["due_at"], "2030-01-05T12:00:00Z");
    assert_eq!(listed.body["labs"][1]["due_at"], "2030-01-05T12:00:00Z");
    let statuses: Vec<(&str, &str, &str)> = listed.body["labs"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|lab| {
            (
                lab["slug"].as_str().unwrap_or_default(),
                lab["batch_name"].as_str().unwrap_or_default(),
                lab["status"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        statuses,
        [
            ("G21", "Year 3 Batch 1", "not_started"),
            ("G22", "Year 3 Batch 1", "graded")
        ]
    );
    let sentiment = labs.body["labs"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|lab| lab["slug"] == "G22")
        .ok_or("the lab list misses G22")?;
    assert_eq!(
        sentiment["batches"],
        json!([{ "id": batch, "name": "Year 3 Batch 1", "submitted": 1, "enrolled": 1 }])
    );
    Ok(())
}

#[tokio::test]
async fn the_lab_page_shows_the_manifest_and_serves_the_bundle() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let batch = cohort();
    let slot = studio
        .class_slot(&author, &batch, "Y3 Batch 1", (3, 1))
        .await?;
    let lab = studio
        .create_lab(&author, "G09", "Tiny CNN", "training_slice")
        .await?;
    studio.bundle(&author, &lab, 1).await?;
    let published = studio.publish(&author, &lab, &batch, Some(&slot)).await?;
    let assignment = crate::text(&published.body["id"]);
    let learner = studio.student_of(&batch)?;

    let page = studio
        .send(
            &learner,
            Method::GET,
            &format!("/assigned/{assignment}"),
            None,
        )
        .await?;
    let notebook = studio
        .download(
            &learner,
            &format!("/assigned/{assignment}/files/notebook.ipynb"),
        )
        .await?;

    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    assert_eq!(page.body["lab"]["title"], "Tiny CNN");
    assert_eq!(page.body["lab"]["class_slot"]["name"], "Y3 Batch 1");
    assert_eq!(page.body["manifest"]["runtime"], "server");
    assert_eq!(page.body["manifest"]["memory_mb"], 1024);
    assert_eq!(page.body["files"], json!(["notebook.ipynb"]));
    assert_eq!(notebook, b"notebook.ipynb of version 1");
    let checks = studio
        .send(
            &learner,
            Method::GET,
            &format!("/assigned/{assignment}/files/checks.py"),
            None,
        )
        .await?;
    assert_eq!(checks.status, StatusCode::NOT_FOUND);
    assert!(!checks.body.to_string().contains("checks.py of version"));
    Ok(())
}

#[tokio::test]
async fn a_lab_that_has_not_opened_cannot_be_read() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let lab = studio
        .create_lab(&author, "G21", "Kannada news classification", "class_model")
        .await?;
    studio.bundle(&author, &lab, 1).await?;
    let batch = cohort();
    let scheduled = studio
        .send(
            &author,
            Method::POST,
            &format!("/labs/{lab}/versions/1/assignments"),
            Some(json!({
                "cohort_id": batch,
                "class_slot_id": null,
                "opens_at": studio.at(2, 0)?,
                "due_at": studio.at(9, 0)?,
            })),
        )
        .await?;
    let assignment = crate::text(&scheduled.body["id"]);
    let learner = studio.student_of(&batch)?;

    let page = studio
        .send(
            &learner,
            Method::GET,
            &format!("/assigned/{assignment}"),
            None,
        )
        .await?;
    let file = studio
        .send(
            &learner,
            Method::GET,
            &format!("/assigned/{assignment}/files/notebook.ipynb"),
            None,
        )
        .await?;

    assert_eq!(page.status, StatusCode::NOT_FOUND);
    assert_eq!(page.body["code"], "assignment_not_found");
    assert_eq!(file.status, StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test]
async fn a_student_cannot_open_a_lab_published_to_another_batch() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let lab = studio
        .create_lab(&author, "G21", "Kannada news classification", "class_model")
        .await?;
    studio.bundle(&author, &lab, 1).await?;
    let published = studio.publish(&author, &lab, &cohort(), None).await?;
    let assignment = text(&published.body["id"]);
    let outsider = studio.student_of(&cohort())?;

    let listed = studio
        .send(&outsider, Method::GET, "/assigned", None)
        .await?;
    let page = studio
        .send(
            &outsider,
            Method::GET,
            &format!("/assigned/{assignment}"),
            None,
        )
        .await?;
    let file = studio
        .send(
            &student(),
            Method::GET,
            &format!("/assigned/{assignment}/files/notebook.ipynb"),
            None,
        )
        .await?;

    assert_eq!(listed.body["labs"], json!([]));
    assert_eq!(page.status, StatusCode::NOT_FOUND);
    assert_eq!(file.status, StatusCode::NOT_FOUND);
    Ok(())
}

use axum::http::{Method, StatusCode, header};
use serde_json::json;

use crate::support::{TestResult, expect, private, shared, studio, text};

const ROWS: &[u8] = b"name,score\nasha,9\nravi,7\n";

#[tokio::test]
async fn data_marked_as_personal_cannot_be_shared() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let mut details = shared("Interview notes");
    details["personal_data"] = json!(true);

    let refused = studio.add(&owner, &[("notes.csv", ROWS)], &details).await?;

    expect(&refused, StatusCode::CONFLICT)?;
    assert!(
        refused.body["message"]
            .as_str()
            .is_some_and(|message| message.contains("personal data"))
    );
    let mut kept_private = private("Interview notes");
    kept_private["personal_data"] = json!(true);
    let (id, _) = studio
        .added(&owner, &[("notes.csv", ROWS)], &kept_private)
        .await?;
    let mut share_later = shared("Interview notes");
    share_later["personal_data"] = json!(true);
    let update = studio
        .send(
            &owner,
            Method::PUT,
            &format!("/datasets/{id}"),
            Some(&share_later),
        )
        .await?;
    expect(&update, StatusCode::CONFLICT)?;
    Ok(())
}

#[tokio::test]
async fn sharing_needs_a_licence() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let mut details = shared("Quiz marks");
    details["licence"] = json!("  ");

    let refused = studio.add(&owner, &[("marks.csv", ROWS)], &details).await?;

    expect(&refused, StatusCode::CONFLICT)?;
    assert!(
        refused.body["message"]
            .as_str()
            .is_some_and(|message| message.contains("licence"))
    );
    Ok(())
}

#[tokio::test]
async fn a_reupload_adds_a_version_and_keeps_the_old_files() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let (id, slug) = studio
        .added(&owner, &[("marks.csv", ROWS)], &private("Quiz marks"))
        .await?;
    let upload = studio
        .upload(&owner, &[("marks.csv", b"name,score\nasha,10\n")])
        .await?;

    let added = studio
        .send(
            &owner,
            Method::POST,
            &format!("/datasets/{id}/versions"),
            Some(&json!({ "upload_id": upload })),
        )
        .await?;

    expect(&added, StatusCode::CREATED)?;
    assert_eq!(added.body["version"], 2);
    assert_eq!(slug, "quiz-marks");
    assert_eq!(
        std::fs::read(studio.file(&id, 1, "marks.csv"))?,
        ROWS.to_vec()
    );
    assert_eq!(
        std::fs::read(studio.file(&id, 2, "marks.csv"))?,
        b"name,score\nasha,10\n".to_vec()
    );
    let detail = studio
        .send(&owner, Method::GET, &format!("/datasets/{id}"), None)
        .await?;
    assert_eq!(detail.body["dataset"]["version"], 2);
    let versions: Vec<u64> = detail.body["versions"]
        .as_array()
        .ok_or("no versions")?
        .iter()
        .filter_map(|version| version["version"].as_u64())
        .collect();
    assert_eq!(versions, [2, 1]);
    let first = studio
        .send(
            &owner,
            Method::GET,
            &format!("/datasets/{id}/preview?version=1"),
            None,
        )
        .await?;
    assert_eq!(first.body["table"]["rows"][0][1], "9");
    let latest = studio
        .send(
            &owner,
            Method::GET,
            &format!("/datasets/{id}/preview"),
            None,
        )
        .await?;
    assert_eq!(latest.body["table"]["columns"], json!(["name", "score"]));
    assert_eq!(latest.body["table"]["rows"][0][1], "10");
    Ok(())
}

#[tokio::test]
async fn only_the_owner_adds_a_version() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let classmate = studio.student().await?;
    let (id, _) = studio
        .added(&owner, &[("marks.csv", ROWS)], &shared("Quiz marks"))
        .await?;
    let upload = studio.upload(&classmate, &[("marks.csv", ROWS)]).await?;

    let refused = studio
        .send(
            &classmate,
            Method::POST,
            &format!("/datasets/{id}/versions"),
            Some(&json!({ "upload_id": upload })),
        )
        .await?;

    expect(&refused, StatusCode::FORBIDDEN)?;
    Ok(())
}

#[tokio::test]
async fn a_second_dataset_with_the_same_name_gets_its_own_slug() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let other = studio.student().await?;

    let (_, first) = studio
        .added(&owner, &[("a.csv", ROWS)], &shared("Quiz marks"))
        .await?;
    let (_, second) = studio
        .added(&other, &[("a.csv", ROWS)], &private("Quiz  Marks!"))
        .await?;

    assert_eq!(first, "quiz-marks");
    assert_eq!(second, "quiz-marks-2");
    Ok(())
}

#[tokio::test]
async fn unsafe_file_names_are_refused() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let started = studio.send(&owner, Method::POST, "/uploads", None).await?;
    let upload = text(&started.body["id"])?;

    let dotted = studio.put_file(&owner, &upload, ".env", b"x").await?;
    let climbing = studio
        .put_file(&owner, &upload, "data/..%2F..%2Fescape.csv", b"x")
        .await?;

    expect(&dotted, StatusCode::UNPROCESSABLE_ENTITY)?;
    expect(&climbing, StatusCode::UNPROCESSABLE_ENTITY)?;
    Ok(())
}

#[tokio::test]
async fn images_are_previewed_and_served_with_their_own_type() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let classmate = studio.student().await?;
    let (id, _) = studio
        .added(
            &owner,
            &[
                ("cats/one.png", b"\x89PNG one"),
                ("cats/two.svg", b"<svg/>"),
            ],
            &shared("Cats"),
        )
        .await?;

    let preview = studio
        .send(
            &classmate,
            Method::GET,
            &format!("/datasets/{id}/preview"),
            None,
        )
        .await?;
    let image = studio
        .raw(
            &classmate,
            &format!("/datasets/{id}/versions/1/images/cats/one.png"),
        )
        .await?;
    let svg = studio
        .raw(
            &classmate,
            &format!("/datasets/{id}/versions/1/images/cats/two.svg"),
        )
        .await?;

    assert_eq!(preview.body["images"], json!(["cats/one.png"]));
    assert_eq!(image.status(), StatusCode::OK);
    assert_eq!(
        image
            .headers()
            .get(header::CONTENT_TYPE)
            .map(axum::http::HeaderValue::as_bytes),
        Some(b"image/png".as_slice())
    );
    assert_eq!(svg.status(), StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test]
async fn deleting_a_dataset_removes_its_files() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let classmate = studio.student().await?;
    let (id, _) = studio
        .added(&owner, &[("marks.csv", ROWS)], &shared("Quiz marks"))
        .await?;

    let by_classmate = studio
        .send(&classmate, Method::DELETE, &format!("/datasets/{id}"), None)
        .await?;
    let by_owner = studio
        .send(&owner, Method::DELETE, &format!("/datasets/{id}"), None)
        .await?;

    expect(&by_classmate, StatusCode::FORBIDDEN)?;
    expect(&by_owner, StatusCode::NO_CONTENT)?;
    assert!(!studio.file(&id, 1, "marks.csv").exists());
    assert_eq!(studio.visible_names(&owner).await?, Vec::<String>::new());
    Ok(())
}

#[tokio::test]
async fn students_keep_datasets_private_while_sharing_is_off() -> TestResult {
    let studio = studio().await?;
    let student = studio.student().await?;
    let researcher = studio.researcher().await?;
    studio
        .state
        .features
        .set(&studio_datasets::STUDENTS_SHARE, &json!(false))?;

    let refused = studio
        .add(&student, &[("marks.csv", ROWS)], &shared("Quiz marks"))
        .await?;
    let (id, _) = studio
        .added(&student, &[("marks.csv", ROWS)], &private("Quiz marks"))
        .await?;
    let share_later = studio
        .send(
            &student,
            Method::PUT,
            &format!("/datasets/{id}"),
            Some(&shared("Quiz marks")),
        )
        .await?;
    let by_researcher = studio
        .add(&researcher, &[("marks.csv", ROWS)], &shared("Lab marks"))
        .await?;

    expect(&refused, StatusCode::FORBIDDEN)?;
    assert!(
        refused.body["message"]
            .as_str()
            .is_some_and(|message| message.contains("turned off sharing"))
    );
    expect(&share_later, StatusCode::FORBIDDEN)?;
    expect(&by_researcher, StatusCode::CREATED)?;
    Ok(())
}

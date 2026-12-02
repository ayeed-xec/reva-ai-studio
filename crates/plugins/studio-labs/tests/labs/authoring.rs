use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_ports::blobs::{BlobKey, BlobStore};

use crate::{Studio, TestResult, cohort, faculty, manifest, text};

#[tokio::test]
async fn a_new_lab_starts_as_an_editable_draft() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let lab = studio
        .create_lab(&author, "G21", "Kannada news classification", "class_model")
        .await?;

    let edited = studio
        .send(
            &author,
            Method::PUT,
            &format!("/labs/{lab}/versions/1/manifest"),
            Some(manifest("frozen_model")),
        )
        .await?;
    studio.bundle(&author, &lab, 1).await?;
    let detail = studio
        .send(&author, Method::GET, &format!("/labs/{lab}"), None)
        .await?;

    assert_eq!(edited.status, StatusCode::NO_CONTENT, "{}", edited.body);
    let version = &detail.body["versions"][0];
    assert_eq!(version["number"], 1);
    assert_eq!(version["manifest"]["rung"], "frozen_model");
    assert_eq!(version["published_at"], serde_json::Value::Null);
    assert_eq!(version["files"], json!(["checks.py", "notebook.ipynb"]));
    Ok(())
}

#[tokio::test]
async fn a_published_version_cannot_change() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let lab = studio
        .create_lab(&author, "G21", "Kannada news classification", "class_model")
        .await?;
    studio.bundle(&author, &lab, 1).await?;
    let published = studio.publish(&author, &lab, &cohort(), None).await?;
    assert_eq!(published.status, StatusCode::CREATED, "{}", published.body);

    let edit = studio
        .send(
            &author,
            Method::PUT,
            &format!("/labs/{lab}/versions/1/manifest"),
            Some(manifest("cpu_only")),
        )
        .await?;
    let replace = studio
        .upload(
            &author,
            &format!("/labs/{lab}/versions/1/files/notebook.ipynb"),
            b"changed after publishing",
        )
        .await?;
    let remove = studio
        .send(
            &author,
            Method::DELETE,
            &format!("/labs/{lab}/versions/1/files/checks.py"),
            None,
        )
        .await?;

    for refused in [&edit, &replace, &remove] {
        assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
        assert_eq!(refused.body["code"], "version_published");
    }
    assert_eq!(
        text(&edit.body["message"]),
        "Version 1 of G21 is published and cannot change. Start a new version to make changes."
    );
    let notebook = studio
        .download(
            &author,
            &format!("/labs/{lab}/versions/1/files/notebook.ipynb"),
        )
        .await?;
    assert_eq!(notebook, b"notebook.ipynb of version 1");
    Ok(())
}

#[tokio::test]
async fn the_database_refuses_to_change_a_published_version() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let lab = studio
        .create_lab(&author, "G21", "Kannada news classification", "class_model")
        .await?;
    studio.bundle(&author, &lab, 1).await?;
    studio.publish(&author, &lab, &cohort(), None).await?;

    let changed = sqlx::query("UPDATE labs_versions SET rung = 'cpu_only' WHERE lab_id = $1::uuid")
        .bind(&lab)
        .execute(studio.database.db().pool())
        .await;

    let refusal = changed
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();
    assert!(
        refusal.contains("is published and cannot change"),
        "{refusal}"
    );
    Ok(())
}

#[tokio::test]
async fn a_new_version_copies_the_bundle_and_stays_editable() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let lab = studio
        .create_lab(&author, "G21", "Kannada news classification", "class_model")
        .await?;
    studio.bundle(&author, &lab, 1).await?;
    let early = studio
        .send(
            &author,
            Method::POST,
            &format!("/labs/{lab}/versions"),
            None,
        )
        .await?;
    studio.publish(&author, &lab, &cohort(), None).await?;

    let started = studio
        .send(
            &author,
            Method::POST,
            &format!("/labs/{lab}/versions"),
            None,
        )
        .await?;
    let replaced = studio
        .upload(
            &author,
            &format!("/labs/{lab}/versions/2/files/notebook.ipynb"),
            b"second edition",
        )
        .await?;

    assert_eq!(early.status, StatusCode::CONFLICT, "{}", early.body);
    assert_eq!(early.body["code"], "draft_exists");
    assert_eq!(started.status, StatusCode::CREATED, "{}", started.body);
    assert_eq!(started.body["number"], 2);
    assert_eq!(replaced.status, StatusCode::NO_CONTENT, "{}", replaced.body);
    let first = studio
        .download(
            &author,
            &format!("/labs/{lab}/versions/1/files/notebook.ipynb"),
        )
        .await?;
    let checks = studio
        .download(&author, &format!("/labs/{lab}/versions/2/files/checks.py"))
        .await?;
    assert_eq!(first, b"notebook.ipynb of version 1");
    assert_eq!(checks, b"checks.py of version 1");
    Ok(())
}

#[tokio::test]
async fn a_slug_is_used_by_one_lab_only() -> TestResult {
    let studio = Studio::new().await?;
    studio
        .create_lab(
            &faculty(),
            "G21",
            "Kannada news classification",
            "class_model",
        )
        .await?;

    let second = studio
        .send(
            &faculty(),
            Method::POST,
            "/labs",
            Some(
                json!({ "slug": "G21", "title": "Another lab", "manifest": manifest("cpu_only") }),
            ),
        )
        .await?;

    assert_eq!(second.status, StatusCode::CONFLICT);
    assert_eq!(second.body["code"], "slug_taken");
    Ok(())
}

#[tokio::test]
async fn a_training_lab_must_run_on_a_server_notebook() -> TestResult {
    let studio = Studio::new().await?;
    let mut browser_training = manifest("training_slice");
    browser_training["runtime"] = json!("browser");

    let refused = studio
        .send(
            &faculty(),
            Method::POST,
            "/labs",
            Some(json!({ "slug": "G30", "title": "Tiny CNN", "manifest": browser_training })),
        )
        .await?;

    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(text(&refused.body["message"]).starts_with("runtime:"));
    Ok(())
}

#[tokio::test]
async fn a_faculty_member_sees_only_their_own_labs() -> TestResult {
    let studio = Studio::new().await?;
    let owner = faculty();
    let colleague = faculty();
    let lab = studio
        .create_lab(&owner, "G21", "Kannada news classification", "class_model")
        .await?;

    let listed = studio.send(&colleague, Method::GET, "/labs", None).await?;
    let opened = studio
        .send(&colleague, Method::GET, &format!("/labs/{lab}"), None)
        .await?;

    assert_eq!(listed.body["labs"], json!([]));
    assert_eq!(opened.status, StatusCode::NOT_FOUND);
    assert_eq!(opened.body["code"], "lab_not_found");
    Ok(())
}

#[tokio::test]
async fn bundle_files_are_stored_under_the_lab_version() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let lab = studio
        .create_lab(&author, "G21", "Kannada news classification", "class_model")
        .await?;

    studio.bundle(&author, &lab, 1).await?;

    let simple = lab.replace('-', "");
    let stored = studio
        .files
        .list(&BlobKey::new(format!("labs/{simple}/v1"))?)
        .await?;
    assert_eq!(stored.len(), 2);
    Ok(())
}

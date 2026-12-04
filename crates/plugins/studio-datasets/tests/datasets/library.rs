use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_ports::datasets::{DatasetError, DatasetLibrary, DatasetSlug};
use studio_ports::roster::PersonId;
use uuid::Uuid;

use crate::support::{TestResult, expect, private, shared, studio};

const ROWS: &[u8] = b"name,score\nasha,9\n";

#[tokio::test]
async fn a_dataset_added_to_the_notebook_is_mounted_at_its_newest_version() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let (id, slug) = studio
        .added(&owner, &[("marks.csv", ROWS)], &private("Quiz marks"))
        .await?;
    let upload = studio.upload(&owner, &[("marks.csv", ROWS)]).await?;
    studio
        .send(
            &owner,
            Method::POST,
            &format!("/datasets/{id}/versions"),
            Some(&json!({ "upload_id": upload })),
        )
        .await?;

    let added = studio
        .send(
            &owner,
            Method::PUT,
            &format!("/datasets/{id}/notebook"),
            None,
        )
        .await?;

    expect(&added, StatusCode::NO_CONTENT)?;
    let mounted = studio
        .library
        .notebook_datasets(PersonId::from_uuid(owner.id))
        .await?;
    assert_eq!(mounted.len(), 1);
    assert_eq!(mounted[0].slug.to_string(), slug);
    assert_eq!(mounted[0].folder, format!("{id}/v2"));
    assert_eq!(mounted[0].version, 2);
    let listed = studio.send(&owner, Method::GET, "/datasets", None).await?;
    assert_eq!(listed.body["datasets"][0]["in_notebook"], true);
    assert_eq!(
        listed.body["datasets"][0]["notebook_path"],
        "~/datasets/quiz-marks/"
    );
    let removed = studio
        .send(
            &owner,
            Method::DELETE,
            &format!("/datasets/{id}/notebook"),
            None,
        )
        .await?;
    expect(&removed, StatusCode::NO_CONTENT)?;
    assert_eq!(
        studio
            .library
            .notebook_datasets(PersonId::from_uuid(owner.id))
            .await?,
        Vec::new()
    );
    Ok(())
}

#[tokio::test]
async fn a_hidden_dataset_leaves_other_peoples_notebooks() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let classmate = studio.student().await?;
    let faculty = studio.faculty().await?;
    let (id, _) = studio
        .added(&owner, &[("marks.csv", ROWS)], &shared("Quiz marks"))
        .await?;
    for person in [&owner, &classmate] {
        studio
            .send(
                person,
                Method::PUT,
                &format!("/datasets/{id}/notebook"),
                None,
            )
            .await?;
    }

    studio
        .send(
            &faculty,
            Method::POST,
            &format!("/datasets/{id}/hide"),
            Some(&json!({ "reason": "Under review" })),
        )
        .await?;

    let for_classmate = studio
        .library
        .notebook_datasets(PersonId::from_uuid(classmate.id))
        .await?;
    let for_owner = studio
        .library
        .notebook_datasets(PersonId::from_uuid(owner.id))
        .await?;
    assert_eq!(for_classmate, Vec::new());
    assert_eq!(for_owner.len(), 1);
    Ok(())
}

#[tokio::test]
async fn jobs_attach_only_datasets_the_person_can_see() -> TestResult {
    let studio = studio().await?;
    let owner = studio.researcher().await?;
    let other = studio.researcher().await?;
    let (_, open) = studio
        .added(&owner, &[("a.csv", ROWS)], &shared("Open data"))
        .await?;
    let (_, closed) = studio
        .added(&owner, &[("a.csv", ROWS)], &private("Closed data"))
        .await?;
    let open = DatasetSlug::new(open)?;
    let closed = DatasetSlug::new(closed)?;
    studio.copied().await?;

    let attached = studio
        .library
        .attachable(PersonId::from_uuid(other.id), std::slice::from_ref(&open))
        .await?;
    let refused = studio
        .library
        .attachable(PersonId::from_uuid(other.id), &[open, closed.clone()])
        .await;

    assert_eq!(attached.len(), 1);
    assert_eq!(refused, Err(DatasetError::NotVisible(closed)));
    assert_eq!(studio.library.claim().as_deref(), Some("studio-datasets"));
    Ok(())
}

#[tokio::test]
async fn small_json_lines_datasets_are_offered_for_class_fine_tuning() -> TestResult {
    let studio = studio().await?;
    let owner = studio.student().await?;
    let examples = b"{\"text\":\"Q: 2+2? A: 4\"}\n";
    let (id, _) = studio
        .added(&owner, &[("train.jsonl", examples)], &private("Arithmetic"))
        .await?;
    studio
        .added(&owner, &[("marks.csv", ROWS)], &private("Not lines"))
        .await?;
    studio
        .added(
            &owner,
            &[("big.jsonl", "{\"text\":\"x\"}\n".repeat(100).as_bytes())],
            &private("Too big"),
        )
        .await?;
    let person = PersonId::from_uuid(owner.id);

    let offered = studio.library.small_text_datasets(person, 200).await?;
    let text = studio
        .library
        .small_text(person, Uuid::parse_str(&id)?, 200)
        .await?;
    let someone_else = studio
        .library
        .small_text(
            PersonId::from_uuid(Uuid::now_v7()),
            Uuid::parse_str(&id)?,
            200,
        )
        .await?;

    assert_eq!(
        offered
            .iter()
            .map(|dataset| dataset.name.as_str())
            .collect::<Vec<_>>(),
        ["Arithmetic"]
    );
    assert_eq!(
        text.map(|text| text.content).as_deref(),
        Some("{\"text\":\"Q: 2+2? A: 4\"}\n")
    );
    assert!(someone_else.is_none());
    Ok(())
}

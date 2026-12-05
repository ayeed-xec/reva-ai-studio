use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_plugin::Plugin;

use crate::support::{GIB, TestResult, expect, private, studio, text};

#[tokio::test]
async fn an_upload_past_the_storage_limit_is_refused() -> TestResult {
    let studio = studio().await?;
    let student = studio.student().await?;
    studio.used_space(&student, GIB - 10).await?;
    let started = studio
        .send(&student, Method::POST, "/uploads", None)
        .await?;
    expect(&started, StatusCode::CREATED)?;
    assert_eq!(started.body["left_bytes"], 10);
    let upload = text(&started.body["id"])?;

    let fits = studio
        .put_file(&student, &upload, "small.txt", b"12345")
        .await?;
    let too_big = studio
        .put_file(&student, &upload, "big.txt", b"0123456789")
        .await?;

    expect(&fits, StatusCode::CREATED)?;
    expect(&too_big, StatusCode::PAYLOAD_TOO_LARGE)?;
    assert!(
        too_big.body["message"]
            .as_str()
            .is_some_and(|message| message.contains("ask for more storage"))
    );
    Ok(())
}

#[tokio::test]
async fn a_full_allowance_refuses_a_new_upload() -> TestResult {
    let studio = studio().await?;
    let student = studio.student().await?;
    studio.used_space(&student, GIB).await?;

    let started = studio
        .send(&student, Method::POST, "/uploads", None)
        .await?;

    expect(&started, StatusCode::PAYLOAD_TOO_LARGE)?;
    Ok(())
}

#[tokio::test]
async fn researchers_get_the_larger_allowance() -> TestResult {
    let studio = studio().await?;
    let student = studio.student().await?;
    let researcher = studio.researcher().await?;

    let for_student = studio.send(&student, Method::GET, "/storage", None).await?;
    let for_researcher = studio
        .send(&researcher, Method::GET, "/storage", None)
        .await?;

    assert_eq!(for_student.body["limit_bytes"], GIB);
    assert_eq!(for_researcher.body["limit_bytes"], 2 * GIB);
    Ok(())
}

#[tokio::test]
async fn an_approved_storage_request_raises_the_limit() -> TestResult {
    let studio = studio().await?;
    let student = studio.student().await?;
    let admin = studio.admin().await?;
    studio.used_space(&student, GIB).await?;
    let ask = json!({ "gib": 3, "reason": "Final-year project images" });

    let asked = studio
        .send(&student, Method::POST, "/storage/requests", Some(&ask))
        .await?;
    let again = studio
        .send(&student, Method::POST, "/storage/requests", Some(&ask))
        .await?;
    let inbox = studio.send(&admin, Method::GET, "/requests", None).await?;
    let by_student = studio
        .send(&student, Method::GET, "/requests", None)
        .await?;

    expect(&asked, StatusCode::CREATED)?;
    expect(&again, StatusCode::CONFLICT)?;
    expect(&by_student, StatusCode::FORBIDDEN)?;
    assert_eq!(inbox.body["requests"][0]["person"], "Fixture student");
    assert_eq!(inbox.body["requests"][0]["used_bytes"], GIB);
    let request = text(&asked.body["id"])?;
    let approved = studio
        .send(
            &admin,
            Method::POST,
            &format!("/requests/{request}/approve"),
            Some(&json!({ "gib": 2, "note": "Two is enough for now" })),
        )
        .await?;
    expect(&approved, StatusCode::NO_CONTENT)?;
    let storage = studio.send(&student, Method::GET, "/storage", None).await?;
    assert_eq!(storage.body["limit_bytes"], 3 * GIB);
    assert_eq!(storage.body["requests"][0]["status"], "approved");
    assert_eq!(storage.body["requests"][0]["granted_gib"], 2);
    let told = studio.told().await?;
    assert_eq!(
        told.iter()
            .map(|request| (
                request.recipient.as_uuid(),
                request.topic,
                request.facts.clone()
            ))
            .collect::<Vec<_>>(),
        [(
            student.id,
            "datasets.storage_decided",
            std::collections::BTreeMap::from([
                ("decision", "approved".to_owned()),
                (
                    "extra",
                    "You have 2 GB more to keep datasets in.".to_owned()
                ),
                ("note", "Two is enough for now".to_owned()),
            ]),
        )]
    );
    let twice = studio
        .send(
            &admin,
            Method::POST,
            &format!("/requests/{request}/decline"),
            Some(&json!({})),
        )
        .await?;
    expect(&twice, StatusCode::CONFLICT)?;
    Ok(())
}

#[tokio::test]
async fn admins_see_who_uses_how_much() -> TestResult {
    let studio = studio().await?;
    let student = studio.student().await?;
    let admin = studio.admin().await?;
    studio
        .added(&student, &[("a.csv", b"x,y\n1,2\n")], &private("Mine"))
        .await?;

    let usage = studio.send(&admin, Method::GET, "/usage", None).await?;
    let refused = studio.send(&student, Method::GET, "/usage", None).await?;

    expect(&usage, StatusCode::OK)?;
    expect(&refused, StatusCode::FORBIDDEN)?;
    assert_eq!(usage.body["people"][0]["name"], "Fixture student");
    assert_eq!(usage.body["people"][0]["used_bytes"], 8);
    assert_eq!(usage.body["people"][0]["limit_bytes"], GIB);
    assert_eq!(usage.body["people"][0]["datasets"], 1);
    Ok(())
}

#[tokio::test]
async fn an_abandoned_upload_is_cleared_after_a_day() -> TestResult {
    let studio = studio().await?;
    let student = studio.student().await?;
    let abandoned = studio.upload(&student, &[("half.csv", b"a,b\n")]).await?;
    let before = studio.send(&student, Method::GET, "/storage", None).await?;
    assert_eq!(before.body["used_bytes"], 4);

    studio.clock.advance(time::Duration::hours(25));
    studio.upload(&student, &[("fresh.csv", b"c\n")]).await?;

    let after = studio.send(&student, Method::GET, "/storage", None).await?;
    assert_eq!(after.body["used_bytes"], 2);
    let finish = studio
        .send(
            &student,
            Method::POST,
            "/datasets",
            Some(&json!({ "upload_id": abandoned, "name": "Late", "kind": "private" })),
        )
        .await?;
    expect(&finish, StatusCode::UNPROCESSABLE_ENTITY)?;
    assert!(!studio.root.join(".incoming").join(&abandoned).exists());
    Ok(())
}

#[tokio::test]
async fn the_features_screen_sets_the_storage_for_each_role() -> TestResult {
    let studio = studio().await?;
    let student = studio.student().await?;
    let researcher = studio.researcher().await?;
    let field = |key: &str| {
        studio
            .plugin
            .policies()
            .iter()
            .find(|field| field.key == key)
            .copied()
            .ok_or(format!("datasets declares no {key}"))
    };
    let student_quota = field("datasets.student_quota_gib")?;
    let researcher_quota = field("datasets.researcher_quota_gib")?;
    assert_eq!(studio.state.policy().number(&student_quota), 1);
    assert_eq!(studio.state.policy().number(&researcher_quota), 2);

    studio.state.features.set(&student_quota, &json!(3))?;
    studio.state.features.set(&researcher_quota, &json!(5))?;

    let for_student = studio.send(&student, Method::GET, "/storage", None).await?;
    let for_researcher = studio
        .send(&researcher, Method::GET, "/storage", None)
        .await?;
    assert_eq!(for_student.body["limit_bytes"], 3 * GIB);
    assert_eq!(for_researcher.body["limit_bytes"], 5 * GIB);
    Ok(())
}

#[tokio::test]
async fn storage_lists_everyone_who_may_keep_datasets() -> TestResult {
    let studio = studio().await?;
    let student = studio.student().await?;
    let researcher = studio.researcher().await?;
    let admin = studio.admin().await?;
    sqlx::query(
        "INSERT INTO role_assignments (id, user_id, role_id, scope, source, created_at, updated_at) \
         SELECT gen_random_uuid(), $1, roles.id, 'global', 'system', now(), now() \
         FROM roles WHERE roles.key = 'researcher'",
    )
    .bind(researcher.id)
    .execute(studio.pool())
    .await?;
    studio
        .added(&student, &[("a.csv", b"x,y\n1,2\n")], &private("Mine"))
        .await?;

    let usage = studio.send(&admin, Method::GET, "/usage", None).await?;

    expect(&usage, StatusCode::OK)?;
    let people = usage.body["people"].as_array().ok_or("no people")?;
    let unused = people
        .iter()
        .find(|person| person["person_id"] == researcher.id.to_string())
        .ok_or("a researcher who stores nothing is missing")?;
    assert_eq!(unused["used_bytes"], 0);
    assert_eq!(unused["datasets"], 0);
    assert_eq!(unused["limit_bytes"], 2 * GIB);
    Ok(())
}

#[tokio::test]
async fn one_file_may_be_no_larger_than_the_space_left() -> TestResult {
    let studio = studio().await?;
    let student = studio.student().await?;
    studio.used_space(&student, GIB - 10).await?;

    let storage = studio.send(&student, Method::GET, "/storage", None).await?;

    expect(&storage, StatusCode::OK)?;
    assert_eq!(storage.body["max_file_bytes"], 10);
    Ok(())
}

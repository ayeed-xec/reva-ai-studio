use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_kaggle::IMPORT;

use crate::fake::HUGE_BYTES;
use crate::support::{ROOM_BYTES, TestResult, expect, studio, studio_with, text, zip};

#[tokio::test]
async fn search_lists_kaggle_datasets_and_says_which_fit() -> TestResult {
    let studio = studio().await?;
    let person = studio.connected().await?;

    let answer = studio
        .send(&person, Method::GET, "/datasets?search=iris", None)
        .await?;

    expect(&answer, StatusCode::OK)?;
    let datasets = answer.body["datasets"].as_array().ok_or("no datasets")?;
    assert_eq!(datasets.len(), 2);
    assert_eq!(datasets[0]["reference"], "uciml/iris");
    assert_eq!(datasets[0]["fits"], true);
    assert_eq!(datasets[0]["licence"], "CC0: Public Domain");
    assert_eq!(
        datasets[0]["url"],
        "https://www.kaggle.com/datasets/uciml/iris"
    );
    assert_eq!(datasets[1]["bytes"], HUGE_BYTES);
    assert_eq!(datasets[1]["fits"], false);
    assert_eq!(answer.body["left_bytes"], ROOM_BYTES);
    Ok(())
}

#[tokio::test]
async fn an_import_downloads_unpacks_and_keeps_the_dataset() -> TestResult {
    let archive = zip(&[
        ("Iris.csv", b"id,species\n1,setosa\n"),
        ("images/readme.txt", b"hello"),
        ("__MACOSX/Iris.csv", b"junk"),
    ]);
    let studio = studio_with(archive).await?;
    let person = studio.connected().await?;

    let started = studio
        .send(
            &person,
            Method::POST,
            "/imports",
            Some(&json!({ "reference": "https://www.kaggle.com/datasets/uciml/iris", "add_to_notebook": true })),
        )
        .await?;
    expect(&started, StatusCode::ACCEPTED)?;
    assert_eq!(started.body["status"], "waiting");
    assert_eq!(started.body["reference"], "uciml/iris");
    let id = text(&started.body["id"])?;

    studio
        .run_job("kaggle.import_dataset", json!({ "import": id }))
        .await?;

    let list = studio.send(&person, Method::GET, "/imports", None).await?;
    let import = &list.body["imports"][0];
    assert_eq!(import["status"], "done", "{import}");
    assert_eq!(import["notebook_path"], "~/datasets/iris-species-1/");
    assert!(text(&import["message"])?.contains("~/datasets/iris-species-1/"));
    let kept = studio
        .shelf
        .kept
        .lock()
        .map_err(|error| error.to_string())?;
    let (dataset, files) = kept.first().ok_or("nothing was kept")?;
    assert_eq!(dataset.name, "Iris Species");
    assert!(dataset.in_notebook);
    assert_eq!(dataset.licence.as_deref(), Some("CC0: Public Domain"));
    assert_eq!(dataset.source, "https://www.kaggle.com/datasets/uciml/iris");
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["Iris.csv", "images/readme.txt"]);
    Ok(())
}

#[tokio::test]
async fn a_dataset_larger_than_the_storage_left_is_refused_before_download() -> TestResult {
    let studio = studio().await?;
    let person = studio.connected().await?;

    let answer = studio
        .send(
            &person,
            Method::POST,
            "/imports",
            Some(&json!({ "reference": "someone/huge-images" })),
        )
        .await?;

    expect(&answer, StatusCode::PAYLOAD_TOO_LARGE)?;
    assert!(text(&answer.body["message"])?.contains("storage left"));
    let list = studio.send(&person, Method::GET, "/imports", None).await?;
    assert_eq!(list.body["imports"], json!([]));
    Ok(())
}

#[tokio::test]
async fn a_dataset_whose_rules_are_not_accepted_fails_with_a_clear_message() -> TestResult {
    let studio = studio().await?;
    let person = studio.connected().await?;
    let started = studio
        .send(
            &person,
            Method::POST,
            "/imports",
            Some(&json!({ "reference": "kaggle/competition-rules" })),
        )
        .await?;
    expect(&started, StatusCode::ACCEPTED)?;

    studio
        .run_job(
            "kaggle.import_dataset",
            json!({ "import": text(&started.body["id"])? }),
        )
        .await?;

    let list = studio.send(&person, Method::GET, "/imports", None).await?;
    let import = &list.body["imports"][0];
    assert_eq!(import["status"], "failed");
    let message = text(&import["message"])?;
    assert!(message.contains("accept its rules or licence"), "{message}");
    assert_eq!(
        studio
            .shelf
            .discarded
            .lock()
            .map_err(|error| error.to_string())?
            .len(),
        1
    );
    Ok(())
}

#[tokio::test]
async fn a_missing_dataset_is_not_found() -> TestResult {
    let studio = studio().await?;
    let person = studio.connected().await?;

    let answer = studio
        .send(
            &person,
            Method::POST,
            "/imports",
            Some(&json!({ "reference": "nobody/missing" })),
        )
        .await?;

    expect(&answer, StatusCode::NOT_FOUND)?;
    Ok(())
}

#[tokio::test]
async fn nobody_can_import_when_the_administrator_turns_import_off() -> TestResult {
    let studio = studio().await?;
    let person = studio.connected().await?;
    studio.state.features.set(&IMPORT, &json!(false))?;

    let search = studio
        .send(&person, Method::GET, "/datasets?search=iris", None)
        .await?;
    let start = studio
        .send(
            &person,
            Method::POST,
            "/imports",
            Some(&json!({ "reference": "uciml/iris" })),
        )
        .await?;

    expect(&search, StatusCode::FORBIDDEN)?;
    expect(&start, StatusCode::FORBIDDEN)?;
    assert!(text(&start.body["message"])?.contains("turned off Kaggle import"));
    let account = studio.send(&person, Method::GET, "/account", None).await?;
    assert_eq!(account.body["import_on"], false);
    Ok(())
}

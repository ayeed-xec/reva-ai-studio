use std::error::Error;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use time::Duration;
use uuid::Uuid;

use crate::support::{Person, Studio, TestResult, expect, studio_with, text, zip};

async fn imported(studio: &Studio, person: &Person) -> Result<String, Box<dyn Error>> {
    let started = studio
        .send(
            person,
            Method::POST,
            "/imports",
            Some(&json!({ "reference": "uciml/iris" })),
        )
        .await?;
    expect(&started, StatusCode::ACCEPTED)?;
    let id = text(&started.body["id"])?;
    studio
        .run_job("kaggle.import_dataset", json!({ "import": id }))
        .await?;
    Ok(id)
}

fn running(studio: &Studio, on: bool) -> TestResult {
    *studio
        .folders
        .running
        .lock()
        .map_err(|error| error.to_string())? = on;
    Ok(())
}

async fn started(studio: &Studio, person: &Person, lab: Uuid) -> Result<Value, Box<dyn Error>> {
    let import = imported(studio, person).await?;
    let answer = studio
        .send(
            person,
            Method::POST,
            "/runs",
            Some(&json!({
                "lab_id": lab,
                "sources": [import],
                "gpu": true,
                "internet": false,
                "understood": true
            })),
        )
        .await?;
    expect(&answer, StatusCode::CREATED)?;
    Ok(answer.body)
}

#[tokio::test]
async fn a_run_pushes_the_notebook_to_the_persons_own_kaggle_with_gpu_and_the_dataset() -> TestResult
{
    let studio = studio_with(zip(&[("Iris.csv", b"id\n1\n")])).await?;
    let person = studio.connected().await?;
    running(&studio, true)?;
    let lab = Uuid::now_v7();

    let run = started(&studio, &person, lab).await?;

    assert_eq!(run["status"], "queued");
    assert_eq!(run["kernel"], "asha/reva-lab-3-iris-classifier");
    assert_eq!(
        run["url"],
        "https://www.kaggle.com/code/asha/reva-lab-3-iris-classifier"
    );
    assert_eq!(run["sources"], json!(["uciml/iris"]));
    let pushes = studio.kaggle.pushes();
    let push = pushes.first().ok_or("nothing was pushed")?;
    assert_eq!(push["slug"], "asha/reva-lab-3-iris-classifier");
    assert_eq!(push["newTitle"], "REVA Lab 3 Iris Classifier");
    assert_eq!(push["enableGpu"], true);
    assert_eq!(push["enableInternet"], false);
    assert_eq!(push["isPrivate"], true);
    assert_eq!(push["kernelType"], "notebook");
    assert_eq!(push["datasetDataSources"], json!(["uciml/iris"]));
    let notebook: Value = serde_json::from_str(&text(&push["text"])?)?;
    assert_eq!(
        notebook["cells"][0]["metadata"]["tags"][0],
        "reva-kaggle-setup"
    );
    assert!(
        notebook["cells"][0]["source"]
            .to_string()
            .contains("iris-species-1")
    );
    assert_eq!(notebook["cells"][1]["source"][0], "import pandas as pd\n");
    Ok(())
}

#[tokio::test]
async fn a_run_needs_the_person_to_confirm_the_quota_and_data_warning() -> TestResult {
    let studio = studio_with(zip(&[("Iris.csv", b"id\n1\n")])).await?;
    let person = studio.connected().await?;
    running(&studio, true)?;

    let answer = studio
        .send(
            &person,
            Method::POST,
            "/runs",
            Some(&json!({ "lab_id": Uuid::now_v7(), "understood": false })),
        )
        .await?;

    expect(&answer, StatusCode::UNPROCESSABLE_ENTITY)?;
    assert!(text(&answer.body["message"])?.contains("outside the college"));
    assert_eq!(studio.kaggle.pushes(), Vec::<Value>::new());
    Ok(())
}

#[tokio::test]
async fn a_server_notebook_that_is_not_started_cannot_be_sent() -> TestResult {
    let studio = studio_with(zip(&[("Iris.csv", b"id\n1\n")])).await?;
    let person = studio.connected().await?;

    let answer = studio
        .send(
            &person,
            Method::POST,
            "/runs",
            Some(&json!({ "lab_id": Uuid::now_v7(), "understood": true })),
        )
        .await?;

    expect(&answer, StatusCode::CONFLICT)?;
    assert!(text(&answer.body["message"])?.contains("Start your notebook"));
    Ok(())
}

#[tokio::test]
async fn the_run_status_follows_kaggle_and_its_output_comes_back_to_the_notebook() -> TestResult {
    let studio = studio_with(zip(&[("Iris.csv", b"id\n1\n")])).await?;
    let person = studio.connected().await?;
    running(&studio, true)?;
    let lab = Uuid::now_v7();
    let run = started(&studio, &person, lab).await?;
    let id = text(&run["id"])?;

    studio.clock.advance(Duration::seconds(20));
    let list = studio
        .send(&person, Method::GET, &format!("/runs?lab={lab}"), None)
        .await?;
    assert_eq!(list.body["runs"][0]["status"], "running");
    let early = studio
        .send(&person, Method::POST, &format!("/runs/{id}/output"), None)
        .await?;
    expect(&early, StatusCode::CONFLICT)?;

    studio.kaggle.finish();
    studio.clock.advance(Duration::seconds(20));
    let pulled = studio
        .send(&person, Method::POST, &format!("/runs/{id}/output"), None)
        .await?;
    expect(&pulled, StatusCode::ACCEPTED)?;
    assert_eq!(pulled.body["status"], "complete");
    assert_eq!(pulled.body["finished"], true);
    assert_eq!(pulled.body["output"]["status"], "waiting");
    studio
        .run_job("kaggle.pull_output", json!({ "run": id }))
        .await?;

    let run = studio
        .send(&person, Method::GET, &format!("/runs/{id}"), None)
        .await?;
    let output = &run.body["output"];
    assert_eq!(output["status"], "pulled", "{output}");
    assert_eq!(output["files"], 2);
    assert_eq!(output["folder"], "kaggle-output/version-1");
    let written = studio
        .folders
        .written
        .lock()
        .map_err(|error| error.to_string())?
        .clone();
    let paths: Vec<&str> = written.iter().map(|(_, path, _)| path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "kaggle-output/version-1/kaggle-log.txt",
            "kaggle-output/version-1/submission.csv"
        ]
    );
    assert!(
        written
            .iter()
            .all(|(written_lab, _, _)| *written_lab == lab)
    );
    let files = studio
        .send(&person, Method::GET, &format!("/runs/{id}/output"), None)
        .await?;
    assert_eq!(files.body["files"].as_array().map(Vec::len), Some(2));
    let log = studio
        .send(
            &person,
            Method::GET,
            &format!("/runs/{id}/output/kaggle-log.txt"),
            None,
        )
        .await?;
    assert_eq!(log.body, "accuracy 0.97\n");
    Ok(())
}

#[tokio::test]
async fn output_waits_in_the_studio_when_the_notebook_is_stopped() -> TestResult {
    let studio = studio_with(zip(&[("Iris.csv", b"id\n1\n")])).await?;
    let person = studio.connected().await?;
    running(&studio, true)?;
    let run = started(&studio, &person, Uuid::now_v7()).await?;
    let id = text(&run["id"])?;
    running(&studio, false)?;
    studio.kaggle.finish();
    studio.clock.advance(Duration::seconds(20));

    let pulled = studio
        .send(&person, Method::POST, &format!("/runs/{id}/output"), None)
        .await?;
    expect(&pulled, StatusCode::ACCEPTED)?;
    studio
        .run_job("kaggle.pull_output", json!({ "run": id }))
        .await?;

    let run = studio
        .send(&person, Method::GET, &format!("/runs/{id}"), None)
        .await?;
    let output = &run.body["output"];
    assert_eq!(output["status"], "pulled");
    assert_eq!(output["folder"], Value::Null);
    assert!(
        text(&output["message"])?.contains("Start your notebook, then press Pull output again")
    );
    Ok(())
}

#[tokio::test]
async fn one_person_cannot_see_another_persons_run() -> TestResult {
    let studio = studio_with(zip(&[("Iris.csv", b"id\n1\n")])).await?;
    let person = studio.connected().await?;
    running(&studio, true)?;
    let run = started(&studio, &person, Uuid::now_v7()).await?;
    let other = studio.connected().await?;

    let answer = studio
        .send(
            &other,
            Method::GET,
            &format!("/runs/{}", text(&run["id"])?),
            None,
        )
        .await?;

    expect(&answer, StatusCode::NOT_FOUND)?;
    Ok(())
}

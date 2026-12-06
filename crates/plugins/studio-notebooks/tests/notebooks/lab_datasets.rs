use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_plugin::Permission;
use studio_ports::datasets::{DatasetSlug, MountedDataset};
use studio_ports::roster::PersonId;

use crate::support::{Failure, MAINTENANCE, Studio, TestResult, YEAR_ONE, studio};

const ROWS: &[u8] = b"UDI,Air temperature [K]\n1,298.1\n";

fn lite(path: &str) -> String {
    format!("/api/notebooks/lite/{YEAR_ONE}/{path}")
}

fn maintenance() -> Result<MountedDataset, Failure> {
    Ok(MountedDataset {
        slug: DatasetSlug::new(MAINTENANCE)?,
        folder: "0193a1c4-5b6e-7c00-8d00-0000000000a1/v1".to_owned(),
        version: 1,
    })
}

fn student(studio: &Studio) -> PersonId {
    PersonId::from_uuid(studio.student.user().as_uuid())
}

fn names(listing: &Value) -> Vec<String> {
    listing["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["path"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn a_browser_lab_lists_and_serves_the_dataset_its_manifest_declares() -> TestResult {
    let studio = studio(None, true).await?;
    let dataset = maintenance()?;
    studio.datasets.share(student(&studio), dataset.clone());
    studio.datasets.put_file(&dataset, "ai4i2020.csv", ROWS);
    let added = MountedDataset {
        slug: DatasetSlug::new("quiz-marks")?,
        folder: "0193a1c4-5b6e-7c00-8d00-0000000000a2/v3".to_owned(),
        version: 3,
    };
    studio
        .datasets
        .add_to_notebook(student(&studio), added.clone());
    studio.datasets.put_file(&added, "images/first.png", b"png");

    let root = studio
        .call(Method::GET, &lite("api/contents/all.json"), None)
        .await?
        .json()?;
    let datasets = studio
        .call(Method::GET, &lite("api/contents/datasets/all.json"), None)
        .await?
        .json()?;
    let folder = studio
        .call(
            Method::GET,
            &lite(&format!("api/contents/datasets/{MAINTENANCE}/all.json")),
            None,
        )
        .await?
        .json()?;
    let images = studio
        .call(
            Method::GET,
            &lite("api/contents/datasets/quiz-marks/images/all.json"),
            None,
        )
        .await?
        .json()?;
    let file = studio
        .call(
            Method::GET,
            &lite(&format!("files/datasets/{MAINTENANCE}/ai4i2020.csv")),
            None,
        )
        .await?;

    assert!(names(&root).contains(&"datasets".to_owned()), "{root}");
    assert_eq!(
        names(&datasets),
        [
            format!("datasets/{MAINTENANCE}"),
            "datasets/quiz-marks".to_owned()
        ]
    );
    assert_eq!(datasets["content"][0]["type"], "directory");
    assert_eq!(
        names(&folder),
        [format!("datasets/{MAINTENANCE}/ai4i2020.csv")]
    );
    assert_eq!(folder["content"][0]["size"], ROWS.len());
    assert_eq!(folder["content"][0]["mimetype"], "text/csv");
    assert_eq!(names(&images), ["datasets/quiz-marks/images/first.png"]);
    assert_eq!(file.status, StatusCode::OK);
    assert_eq!(file.text.as_bytes(), ROWS);
    Ok(())
}

#[tokio::test]
async fn home_is_the_notebook_drive_so_the_lab_finds_its_datasets_folder() -> TestResult {
    let studio = studio(None, true).await?;

    let settings = studio
        .call(Method::GET, &lite("jupyter-lite.json"), None)
        .await?
        .json()?;

    let options = &settings["jupyter-config-data"]["litePluginSettings"]["@jupyterlite/pyodide-kernel-extension:kernel"]
        ["loadPyodideOptions"];
    assert_eq!(options["env"]["HOME"], "/drive");
    assert_eq!(options["env"]["IPYTHONDIR"], "/tmp/.ipython");
    Ok(())
}

#[tokio::test]
async fn a_dataset_the_person_may_not_see_is_not_served() -> TestResult {
    let studio = studio(None, true).await?;
    let dataset = maintenance()?;
    studio.datasets.put_file(&dataset, "ai4i2020.csv", ROWS);

    let root = studio
        .call(Method::GET, &lite("api/contents/all.json"), None)
        .await?
        .json()?;
    let folder = studio
        .call(
            Method::GET,
            &lite(&format!("api/contents/datasets/{MAINTENANCE}/all.json")),
            None,
        )
        .await?;
    let file = studio
        .call(
            Method::GET,
            &lite(&format!("files/datasets/{MAINTENANCE}/ai4i2020.csv")),
            None,
        )
        .await?;

    assert!(!names(&root).contains(&"datasets".to_owned()), "{root}");
    assert_eq!(folder.status, StatusCode::NOT_FOUND);
    assert_eq!(file.status, StatusCode::NOT_FOUND);
    assert!(!file.text.contains("298.1"));
    Ok(())
}

#[tokio::test]
async fn only_the_files_of_a_served_dataset_are_served() -> TestResult {
    let studio = studio(None, true).await?;
    let dataset = maintenance()?;
    studio.datasets.share(student(&studio), dataset.clone());
    studio.datasets.put_file(&dataset, "ai4i2020.csv", ROWS);

    for path in [
        format!("files/datasets/{MAINTENANCE}/other.csv"),
        "files/datasets/quiz-marks/ai4i2020.csv".to_owned(),
        format!("files/datasets/{MAINTENANCE}/../checks.py"),
        "files/datasets/checks.py".to_owned(),
    ] {
        let reply = studio.call(Method::GET, &lite(&path), None).await?;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{path}");
        assert!(!reply.text.contains("assert mark"), "{path}");
    }
    Ok(())
}

#[tokio::test]
async fn datasets_above_the_browser_limit_say_the_lab_needs_a_server_notebook() -> TestResult {
    let studio = studio(None, true).await?;
    let admin = studio
        .person("Ravi Iyer", [Permission::FEATURES_MANAGE])
        .await?;
    let saved = studio
        .call_as(
            &admin,
            Method::PUT,
            "/api/settings/features/notebooks",
            Some(&json!({ "on": true, "policy": { "notebooks.browser_datasets_mb": 1 } })),
        )
        .await?;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    let dataset = maintenance()?;
    studio.datasets.share(student(&studio), dataset.clone());
    studio
        .datasets
        .put_file(&dataset, "ai4i2020.csv", &vec![b'1'; 1_000_001]);

    let page = studio
        .call(
            Method::GET,
            &format!("/api/notebooks/labs/{YEAR_ONE}"),
            None,
        )
        .await?
        .json()?;
    let file = studio
        .call(
            Method::GET,
            &lite(&format!("files/datasets/{MAINTENANCE}/ai4i2020.csv")),
            None,
        )
        .await?;

    assert_eq!(page["datasets_too_large"], true);
    assert_eq!(file.status, StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test]
async fn datasets_within_the_browser_limit_open_in_the_browser() -> TestResult {
    let studio = studio(None, true).await?;
    let dataset = maintenance()?;
    studio.datasets.share(student(&studio), dataset.clone());
    studio.datasets.put_file(&dataset, "ai4i2020.csv", ROWS);

    let page = studio
        .call(
            Method::GET,
            &format!("/api/notebooks/labs/{YEAR_ONE}"),
            None,
        )
        .await?
        .json()?;

    assert_eq!(page["datasets_too_large"], false);
    assert_eq!(page["runs_in"], "browser");
    Ok(())
}

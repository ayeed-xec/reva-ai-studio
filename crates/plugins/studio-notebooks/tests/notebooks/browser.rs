use axum::http::{Method, StatusCode};
use studio_ports::datasets::{DatasetSlug, MountedDataset};
use studio_ports::roster::PersonId;
use url::Url;

use crate::support::{LAB_PAGE, TRANSFORMERS, TestResult, YEAR_ONE, YEAR_ONE_GRADING, studio};

fn hub() -> Result<Option<Url>, url::ParseError> {
    Ok(Some(Url::parse("http://127.0.0.1:9/jupyter/")?))
}

#[tokio::test]
async fn opens_a_year_one_lab_in_the_browser_without_starting_a_server() -> TestResult {
    let studio = studio(hub()?, true).await?;

    let reply = studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{YEAR_ONE}/start"),
            None,
        )
        .await?;

    assert_eq!(reply.status, StatusCode::OK);
    let page = reply.json()?;
    assert_eq!(page["title"], "Arrays with NumPy");
    assert_eq!(page["runs_in"], "browser");
    assert_eq!(page["server"], serde_json::Value::Null);
    assert_eq!(page["browser_ready"], true);
    assert_eq!(page["grading_assignment"], YEAR_ONE_GRADING.to_string());
    assert_eq!(
        page["address"],
        format!("/api/notebooks/lite/{YEAR_ONE}/lab/index.html?notebook=intro.ipynb")
    );
    assert_eq!(studio.hub.running_spec(&studio.hub_user()?), None);
    Ok(())
}

#[tokio::test]
async fn preloads_the_lab_files_and_the_model_helper_into_the_browser_notebook() -> TestResult {
    let studio = studio(None, true).await?;
    let lite = format!("/api/notebooks/lite/{YEAR_ONE}");

    let listing = studio
        .call(Method::GET, &format!("{lite}/api/contents/all.json"), None)
        .await?
        .json()?;
    let notebook = studio
        .call(Method::GET, &format!("{lite}/files/intro.ipynb"), None)
        .await?;
    let page = studio
        .call(Method::GET, &format!("{lite}/lab/index.html"), None)
        .await?;
    let settings = studio
        .call(Method::GET, &format!("{lite}/jupyter-lite.json"), None)
        .await?
        .json()?;

    let names: Vec<&str> = listing["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|file| file["name"].as_str())
        .collect();
    assert_eq!(names, ["intro.ipynb", "marks.csv", "reva.py"]);
    assert_eq!(listing["content"][0]["type"], "notebook");
    assert_eq!(notebook.text, r#"{"cells": []}"#);
    assert_eq!(page.status, StatusCode::OK);
    assert_eq!(page.text, LAB_PAGE);
    let policy = page
        .headers
        .get("content-security-policy")
        .and_then(|value| value.to_str().ok())
        .ok_or("the browser notebook has no content security policy")?;
    for rule in [
        "default-src 'self'",
        "connect-src 'self'",
        "frame-ancestors 'self'",
        "object-src 'none'",
        "script-src 'self' 'unsafe-eval' 'wasm-unsafe-eval' 'sha256-MeZS89WlF0u+o0hCvHTBt4q1WHU+U+sJKgbdRUc36mY=';",
    ] {
        assert!(policy.contains(rule), "{rule} is missing from {policy}");
    }
    assert!(!policy.contains("http"), "{policy} lets in another host");
    let data = &settings["jupyter-config-data"];
    assert_eq!(data["appName"], "JupyterLite");
    assert_eq!(data["exposeAppInBrowser"], true);
    assert_eq!(
        data["contentsStorageName"],
        format!("reva-{}-{YEAR_ONE}", studio.student.user().as_uuid())
    );
    Ok(())
}

#[tokio::test]
async fn serves_the_story_worker_under_the_notebook_policy() -> TestResult {
    let studio = studio(None, true).await?;
    let lite = format!("/api/notebooks/lite/{YEAR_ONE}");

    let worker = studio
        .call(Method::GET, &format!("{lite}/story-worker.js"), None)
        .await?;
    let kernel = studio
        .call(Method::GET, &format!("{lite}/story.py"), None)
        .await?;
    let models = studio
        .call(Method::GET, &format!("{lite}/story-models.js"), None)
        .await?;

    let header = |name: &str| {
        worker
            .headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned()
    };
    assert_eq!(worker.status, StatusCode::OK);
    assert_eq!(header("content-type"), "text/javascript");
    assert!(header("content-security-policy").contains("'wasm-unsafe-eval'"));
    assert!(worker.text.contains("./static/pyodide/pyodide.mjs"));
    assert_eq!(kernel.status, StatusCode::OK);
    assert!(kernel.text.contains("def run(code, emit):"));
    assert_eq!(models.status, StatusCode::OK);
    assert!(models.text.contains("env.allowRemoteModels = false"));
    Ok(())
}

#[tokio::test]
async fn never_hands_students_the_hidden_checks_or_the_solution() -> TestResult {
    let studio = studio(None, true).await?;
    let lite = format!("/api/notebooks/lite/{YEAR_ONE}");

    let listing = studio
        .call(Method::GET, &format!("{lite}/api/contents/all.json"), None)
        .await?;
    let checks = studio
        .call(Method::GET, &format!("{lite}/files/checks.py"), None)
        .await?;
    let solution = studio
        .call(Method::GET, &format!("{lite}/files/solution.ipynb"), None)
        .await?;

    assert!(!listing.text.contains("checks.py"), "{}", listing.text);
    assert!(!listing.text.contains("solution"), "{}", listing.text);
    assert_eq!(checks.status, StatusCode::NOT_FOUND);
    assert!(!checks.text.contains("assert mark"));
    assert_eq!(solution.status, StatusCode::NOT_FOUND);
    assert!(!solution.text.contains("answer"));
    Ok(())
}

#[tokio::test]
async fn refuses_the_reference_solution_to_a_student() -> TestResult {
    let studio = studio(None, true).await?;

    let solution = studio
        .call(
            Method::GET,
            &format!("/api/notebooks/labs/{YEAR_ONE}/solution"),
            None,
        )
        .await?;

    assert!(solution.status.is_client_error(), "{}", solution.status);
    assert!(!solution.text.contains("answer"));
    Ok(())
}

#[tokio::test]
async fn explains_when_browser_notebooks_are_not_installed() -> TestResult {
    let studio = studio(None, false).await?;

    let page = studio
        .call(
            Method::GET,
            &format!("/api/notebooks/labs/{YEAR_ONE}"),
            None,
        )
        .await?
        .json()?;
    let app = studio
        .call(
            Method::GET,
            &format!("/api/notebooks/lite/{YEAR_ONE}/lab/index.html"),
            None,
        )
        .await?;

    assert_eq!(page["browser_ready"], false);
    assert_eq!(app.status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(app.text.contains("not installed on this server yet"));
    Ok(())
}

#[tokio::test]
async fn refuses_browser_notebook_paths_that_climb_out_of_the_assets() -> TestResult {
    let studio = studio(None, true).await?;

    for path in [
        "..%2f..%2fCargo.toml",
        "lab/%2e%2e/%2e%2e/Cargo.toml",
        "files/..%2fsecret",
    ] {
        let reply = studio
            .call(
                Method::GET,
                &format!("/api/notebooks/lite/{YEAR_ONE}/{path}"),
                None,
            )
            .await?;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{path}");
    }
    Ok(())
}

#[tokio::test]
async fn starts_a_server_lab_on_the_hub_with_its_files_and_memory() -> TestResult {
    let studio = studio(hub()?, true).await?;

    let page = studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{TRANSFORMERS}/start"),
            None,
        )
        .await?
        .json()?;

    let user = studio.hub_user()?;
    assert_eq!(page["runs_in"], "server");
    assert_eq!(page["server"], "running");
    assert_eq!(
        page["address"],
        format!("http://notebooks.test/jupyter/user/{user}/lab/tree/labs/{TRANSFORMERS}")
    );
    let spec = studio
        .hub
        .running_spec(&user)
        .ok_or("no server is running")?;
    assert_eq!(
        spec.bundle.map(|key| key.to_string()),
        Some(format!("labs/{TRANSFORMERS}/v2"))
    );
    assert_eq!(spec.memory_mib.get(), 2048);
    assert_eq!(spec.datasets, Vec::new());
    Ok(())
}

#[tokio::test]
async fn a_server_lab_mounts_the_datasets_the_person_added_to_their_notebook() -> TestResult {
    let studio = studio(hub()?, true).await?;
    let mounted = MountedDataset {
        slug: DatasetSlug::new("quiz-marks")?,
        folder: "0193a1c4-5b6e-7c00-8d00-0000000000d1/v2".to_owned(),
        version: 2,
    };
    studio.datasets.add_to_notebook(
        PersonId::from_uuid(studio.student.user().as_uuid()),
        mounted.clone(),
    );

    studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{TRANSFORMERS}/start"),
            None,
        )
        .await?;

    let spec = studio
        .hub
        .running_spec(&studio.hub_user()?)
        .ok_or("no server is running")?;
    assert_eq!(spec.datasets, [mounted]);
    Ok(())
}

#[tokio::test]
async fn runs_a_server_lab_in_the_browser_when_no_hub_is_configured() -> TestResult {
    let studio = studio(None, true).await?;

    let page = studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{TRANSFORMERS}/start"),
            None,
        )
        .await?
        .json()?;
    let stop = studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{TRANSFORMERS}/stop"),
            None,
        )
        .await?;

    assert_eq!(page["runs_in"], "browser");
    assert_eq!(stop.status, StatusCode::NO_CONTENT);
    Ok(())
}

#[tokio::test]
async fn says_a_lab_that_is_not_open_cannot_be_found() -> TestResult {
    let studio = studio(None, true).await?;

    let reply = studio
        .call(
            Method::GET,
            &format!("/api/notebooks/labs/{}", uuid::Uuid::now_v7()),
            None,
        )
        .await?;

    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert!(reply.text.contains("Open it from your lab list"));
    Ok(())
}

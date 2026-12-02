use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_plugin::Permission;
use studio_sample::{READ, Sample};

use crate::support::{TestResult, caller, host};

#[tokio::test]
async fn navigation_lists_only_the_entries_the_caller_may_open() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;

    let reader = host
        .send(
            Method::GET,
            "/api/shell/nav",
            Some(caller(&[Permission::SHELL_NAVIGATE, READ])),
            None,
        )
        .await?;
    let outsider = host
        .send(
            Method::GET,
            "/api/shell/nav",
            Some(caller(&[Permission::SHELL_NAVIGATE])),
            None,
        )
        .await?;

    assert_eq!(
        reader.json()?,
        json!({ "entries": [{ "plugin": "sample", "label": "Sample", "path": "/sample" }] })
    );
    assert_eq!(outsider.json()?, json!({ "entries": [] }));
    Ok(())
}

#[tokio::test]
async fn navigation_requires_the_shell_permission() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;

    let answer = host
        .send(Method::GET, "/api/shell/nav", Some(caller(&[READ])), None)
        .await?;

    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    Ok(())
}

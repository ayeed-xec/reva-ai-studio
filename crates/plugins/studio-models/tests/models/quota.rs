use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::support::{GIB, TestResult, expect, studio};

fn declared(name: &str, gib_tenths: u64) -> Value {
    json!({
        "name": name,
        "source": "upload",
        "files": [
            { "path": "config.json", "bytes": 100 },
            { "path": "model.safetensors", "bytes": GIB * gib_tenths / 10 }
        ]
    })
}

#[tokio::test]
async fn a_researcher_cannot_keep_more_than_the_quota() -> TestResult {
    let studio = studio().await?;
    let owner = studio.researcher().await?;
    let other = studio.researcher().await?;

    let first = studio
        .send(&owner, Method::POST, "/models", Some(&declared("one", 9)))
        .await?;
    let second = studio
        .send(&owner, Method::POST, "/models", Some(&declared("two", 9)))
        .await?;
    let third = studio
        .send(&owner, Method::POST, "/models", Some(&declared("three", 9)))
        .await?;
    let elsewhere = studio
        .send(&other, Method::POST, "/models", Some(&declared("one", 9)))
        .await?;
    let listed = studio.send(&owner, Method::GET, "/models", None).await?;

    expect(&first, StatusCode::CREATED)?;
    expect(&second, StatusCode::CREATED)?;
    expect(&third, StatusCode::PAYLOAD_TOO_LARGE)?;
    assert_eq!(third.body["code"], json!("over_storage_limit"));
    expect(&elsewhere, StatusCode::CREATED)?;
    assert_eq!(listed.body["storage"]["quota"], json!(2 * GIB));
    assert_eq!(listed.body["models"].as_array().map(Vec::len), Some(2));
    Ok(())
}

#[tokio::test]
async fn a_model_larger_than_the_policy_allows_is_refused() -> TestResult {
    let studio = studio().await?;
    let owner = studio.researcher().await?;

    let too_big = studio
        .send(&owner, Method::POST, "/models", Some(&declared("big", 12)))
        .await?;
    let removed_then_fits = {
        let first = studio
            .send(&owner, Method::POST, "/models", Some(&declared("a", 9)))
            .await?;
        let second = studio
            .send(&owner, Method::POST, "/models", Some(&declared("b", 9)))
            .await?;
        expect(&first, StatusCode::CREATED)?;
        expect(&second, StatusCode::CREATED)?;
        let id = first.body["id"].as_str().unwrap_or_default().to_owned();
        expect(
            &studio
                .send(&owner, Method::DELETE, &format!("/models/{id}"), None)
                .await?,
            StatusCode::NO_CONTENT,
        )?;
        studio
            .send(&owner, Method::POST, "/models", Some(&declared("c", 9)))
            .await?
    };
    let same_name = studio
        .send(&owner, Method::POST, "/models", Some(&declared("B", 1)))
        .await?;

    expect(&too_big, StatusCode::PAYLOAD_TOO_LARGE)?;
    expect(&removed_then_fits, StatusCode::CREATED)?;
    expect(&same_name, StatusCode::CONFLICT)?;
    Ok(())
}

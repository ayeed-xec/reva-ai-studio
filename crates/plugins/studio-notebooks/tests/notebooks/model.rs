use axum::http::{Method, StatusCode};
use serde_json::json;

use studio_ports::notebooks::NotebookRuntime;
use url::Url;

use crate::support::{Failure, MODEL, Studio, TRANSFORMERS, TestResult, YEAR_ONE, studio};

fn constant<'a>(client: &'a str, name: &str) -> Option<&'a str> {
    client.lines().find_map(|line| {
        line.strip_prefix(name)?
            .strip_prefix(" = \"")?
            .strip_suffix('"')
    })
}

#[tokio::test]
async fn a_model_call_from_the_notebook_reaches_the_gateway_with_the_lab_code() -> TestResult {
    let studio = studio(None, true).await?;
    let client = studio
        .call(
            Method::GET,
            &format!("/api/notebooks/lite/{YEAR_ONE}/files/reva.py"),
            None,
        )
        .await?
        .text;
    let lab = constant(&client, "LAB").ok_or("the helper names no lab")?;
    let models = constant(&client, "MODELS").ok_or("the helper names no model list")?;
    let tokens = constant(&client, "TOKENS").ok_or("the helper names no token address")?;
    let chat = constant(&client, "CHAT").ok_or("the helper names no chat address")?;
    let embeddings =
        constant(&client, "EMBEDDINGS").ok_or("the helper names no embeddings address")?;

    let listed = studio.call(Method::GET, models, None).await?.json()?;
    let minted = studio
        .call(Method::POST, tokens, Some(&json!({ "lab_id": lab })))
        .await?;
    let secret = minted.json()?["secret"]
        .as_str()
        .ok_or("no lab token was minted")?
        .to_owned();
    let answer = studio
        .call_with(
            Method::POST,
            chat,
            Some(&json!({
                "model": listed["data"][0]["id"],
                "messages": [{ "role": "user", "content": "Say hello" }],
            })),
            &[("authorization", &format!("Bearer {secret}"))],
        )
        .await?;

    assert_eq!(lab, "y1-numpy");
    assert_eq!(embeddings, "/api/gateway/v1/embeddings");
    assert_eq!(listed["data"][0]["id"], MODEL);
    assert_eq!(minted.status, StatusCode::CREATED);
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    assert_eq!(
        answer.json()?["choices"][0]["message"]["content"],
        "Hello from the class model."
    );
    let labs: Vec<Option<String>> = wait_for_usage(&studio).await?;
    assert_eq!(labs, [Some("y1-numpy".to_owned())]);
    Ok(())
}

async fn wait_for_usage(
    studio: &crate::support::Studio,
) -> Result<Vec<Option<String>>, crate::support::Failure> {
    for _ in 0..250 {
        let labs: Vec<Option<String>> = sqlx::query_scalar("SELECT lab_id FROM gateway_usage")
            .fetch_all(studio.database.db().pool())
            .await?;
        if !labs.is_empty() {
            return Ok(labs);
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    Ok(Vec::new())
}

async fn mint(studio: &Studio, lab: &str) -> TestResult {
    let minted = studio
        .call(
            Method::POST,
            "/api/gateway/tokens",
            Some(&json!({ "lab_id": lab })),
        )
        .await?;
    assert_eq!(minted.status, StatusCode::CREATED, "{}", minted.text);
    Ok(())
}

async fn tokens_left_after_revocation(
    studio: &Studio,
    expected: usize,
) -> Result<Vec<String>, Failure> {
    let mut labs = Vec::new();
    for _ in 0..250 {
        let listed = studio
            .call(Method::GET, "/api/gateway/tokens", None)
            .await?
            .json()?;
        labs = listed["tokens"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|token| token["lab_id"].as_str().map(str::to_owned))
            .collect();
        if labs.len() == expected {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    Ok(labs)
}

#[tokio::test]
async fn stopping_a_notebook_revokes_its_lab_tokens_and_no_others() -> TestResult {
    let studio = studio(None, true).await?;
    mint(&studio, "y1-numpy").await?;
    mint(&studio, "y1-numpy").await?;
    mint(&studio, "another-lab").await?;

    let stop = studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{YEAR_ONE}/stop"),
            None,
        )
        .await?;

    assert_eq!(stop.status, StatusCode::NO_CONTENT);
    assert_eq!(
        tokens_left_after_revocation(&studio, 1).await?,
        ["another-lab"]
    );
    Ok(())
}

#[tokio::test]
async fn a_notebook_stopped_for_being_idle_loses_its_lab_tokens() -> TestResult {
    let studio = studio(Some(Url::parse("http://127.0.0.1:9/jupyter/")?), true).await?;
    studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{TRANSFORMERS}/start"),
            None,
        )
        .await?;
    mint(&studio, "g31").await?;
    studio.hub.stop_server(&studio.hub_user()?).await?;

    let page = studio
        .call(
            Method::GET,
            &format!("/api/notebooks/labs/{TRANSFORMERS}"),
            None,
        )
        .await?
        .json()?;

    assert_eq!(page["server"], "stopped");
    assert_eq!(
        tokens_left_after_revocation(&studio, 0).await?,
        Vec::<String>::new()
    );
    Ok(())
}

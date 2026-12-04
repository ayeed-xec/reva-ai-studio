use axum::http::{Method, StatusCode};
use serde_json::json;

use crate::support::{CONFIG, TOKENIZER, TestResult, WEIGHTS, expect, studio, text, upload_draft};

#[tokio::test]
async fn an_upload_resumes_where_it_stopped_and_is_checked_at_the_end() -> TestResult {
    let studio = studio().await?;
    let owner = studio.researcher().await?;
    let created = studio
        .send(
            &owner,
            Method::POST,
            "/models",
            Some(&upload_draft("Llama mini")),
        )
        .await?;
    expect(&created, StatusCode::CREATED)?;
    let model = text(&created.body["id"])?;
    let (first, rest) = WEIGHTS.split_at(10);

    let early = studio
        .send(
            &owner,
            Method::POST,
            &format!("/models/{model}/finish"),
            None,
        )
        .await?;
    expect(
        &studio
            .put_part(&owner, &model, "model.safetensors", 0, first)
            .await?,
        StatusCode::OK,
    )?;
    let wrong = studio
        .put_part(&owner, &model, "model.safetensors", 0, rest)
        .await?;
    let resumed = studio
        .put_part(&owner, &model, "model.safetensors", first.len(), rest)
        .await?;
    let unlisted = studio
        .put_part(&owner, &model, "extra.json", 0, b"{}")
        .await?;
    for (path, content) in [("config.json", CONFIG), ("tokenizer.json", TOKENIZER)] {
        expect(
            &studio.put_part(&owner, &model, path, 0, content).await?,
            StatusCode::OK,
        )?;
    }
    let finished = studio
        .send(
            &owner,
            Method::POST,
            &format!("/models/{model}/finish"),
            None,
        )
        .await?;
    let detail = studio.detail(&owner, &model).await?;

    expect(&early, StatusCode::CONFLICT)?;
    expect(&wrong, StatusCode::CONFLICT)?;
    assert_eq!(wrong.body["code"], json!("wrong_offset"));
    expect(&resumed, StatusCode::OK)?;
    assert_eq!(resumed.body["received"], json!(WEIGHTS.len()));
    expect(&unlisted, StatusCode::UNPROCESSABLE_ENTITY)?;
    expect(&finished, StatusCode::NO_CONTENT)?;
    assert_eq!(detail["state"], json!("ready"));
    assert_eq!(detail["architecture"], json!("LlamaForCausalLM"));
    assert_eq!(detail["served_name"], json!("private/llama-mini"));
    assert!(
        detail["checks"]
            .as_array()
            .is_some_and(|checks| checks.iter().all(|check| check["ok"] == json!(true)))
    );
    Ok(())
}

#[tokio::test]
async fn a_model_that_fails_its_checks_cannot_be_started_or_shared() -> TestResult {
    let studio = studio().await?;
    let owner = studio.researcher().await?;
    let config = br#"{"architectures": ["WhisperForConditionalGeneration"]}"#;
    let draft = json!({
        "name": "Whisper",
        "source": "upload",
        "files": [
            { "path": "config.json", "bytes": config.len() },
            { "path": "model.safetensors", "bytes": WEIGHTS.len() }
        ]
    });
    let created = studio
        .send(&owner, Method::POST, "/models", Some(&draft))
        .await?;
    let model = text(&created.body["id"])?;
    expect(
        &studio
            .put_part(&owner, &model, "config.json", 0, config)
            .await?,
        StatusCode::OK,
    )?;
    expect(
        &studio
            .put_part(&owner, &model, "model.safetensors", 0, WEIGHTS)
            .await?,
        StatusCode::OK,
    )?;
    expect(
        &studio
            .send(
                &owner,
                Method::POST,
                &format!("/models/{model}/finish"),
                None,
            )
            .await?,
        StatusCode::NO_CONTENT,
    )?;
    let booking = studio.book(&owner, 40)?;

    let detail = studio.detail(&owner, &model).await?;
    let started = studio
        .send(
            &owner,
            Method::POST,
            &format!("/models/{model}/engine"),
            Some(&json!({ "booking": booking })),
        )
        .await?;

    assert_eq!(detail["state"], json!("failed"));
    assert!(
        detail["problem"]
            .as_str()
            .is_some_and(|problem| !problem.is_empty())
    );
    expect(&started, StatusCode::CONFLICT)?;
    Ok(())
}

#[tokio::test]
async fn a_folder_without_config_json_is_refused_and_names_must_be_safe() -> TestResult {
    let studio = studio().await?;
    let owner = studio.researcher().await?;

    let no_config = studio
        .send(
            &owner,
            Method::POST,
            "/models",
            Some(&json!({
                "name": "loose weights", "source": "upload",
                "files": [{ "path": "model.safetensors", "bytes": 10 }]
            })),
        )
        .await?;
    let escaping = studio
        .send(
            &owner,
            Method::POST,
            "/models",
            Some(&json!({
                "name": "escape", "source": "upload",
                "files": [
                    { "path": "config.json", "bytes": 10 },
                    { "path": "../../etc/passwd", "bytes": 10 }
                ]
            })),
        )
        .await?;

    expect(&no_config, StatusCode::UNPROCESSABLE_ENTITY)?;
    expect(&escaping, StatusCode::UNPROCESSABLE_ENTITY)?;
    Ok(())
}

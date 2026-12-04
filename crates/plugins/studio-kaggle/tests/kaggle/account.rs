use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::secret::SecretSource;

use crate::fake::{KEY, USER};
use crate::support::{TestResult, expect, studio};

#[tokio::test]
async fn a_connected_key_is_sealed_and_never_shown_again() -> TestResult {
    let studio = studio().await?;
    let person = studio.connected().await?;

    let account = studio.send(&person, Method::GET, "/account", None).await?;
    expect(&account, StatusCode::OK)?;
    assert_eq!(account.body["state"], "connected");
    assert_eq!(account.body["username"], USER);
    assert!(!account.body.to_string().contains(KEY));
    let sealed = studio
        .secrets()
        .await?
        .read(&format!("kaggle.key.{}", person.id))
        .await?
        .ok_or("the key was not kept")?;
    assert_eq!(sealed.expose(), KEY);
    let stored: Vec<Vec<u8>> = sqlx::query_scalar("SELECT sealed FROM studio_secrets")
        .fetch_all(studio.pool())
        .await?;
    assert_eq!(stored.len(), 1);
    assert!(
        stored
            .iter()
            .all(|row| !String::from_utf8_lossy(row).contains(KEY))
    );

    let gone = studio
        .send(&person, Method::DELETE, "/account", None)
        .await?;
    expect(&gone, StatusCode::NO_CONTENT)?;
    let account = studio.send(&person, Method::GET, "/account", None).await?;
    assert_eq!(account.body["state"], "not_connected");
    assert!(
        studio
            .secrets()
            .await?
            .read(&format!("kaggle.key.{}", person.id))
            .await?
            .is_none()
    );
    Ok(())
}

#[tokio::test]
async fn a_key_kaggle_refuses_is_not_kept() -> TestResult {
    let studio = studio().await?;
    let person = studio.person().await?;

    let answer = studio
        .send(
            &person,
            Method::PUT,
            "/account",
            Some(&json!({ "username": USER, "key": "wrong-key-0000000" })),
        )
        .await?;

    expect(&answer, StatusCode::UNPROCESSABLE_ENTITY)?;
    assert!(
        answer.body["message"]
            .to_string()
            .contains("did not accept")
    );
    let account = studio.send(&person, Method::GET, "/account", None).await?;
    assert_eq!(account.body["state"], "not_connected");
    Ok(())
}

#[tokio::test]
async fn kaggle_cannot_be_used_before_connecting() -> TestResult {
    let studio = studio().await?;
    let person = studio.person().await?;

    let answer = studio
        .send(&person, Method::GET, "/datasets?search=iris", None)
        .await?;

    expect(&answer, StatusCode::CONFLICT)?;
    assert!(
        answer.body["message"]
            .to_string()
            .contains("Connect your Kaggle account")
    );
    Ok(())
}

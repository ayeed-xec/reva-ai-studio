use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona;
use studio_auth::roles;
use studio_plugin::Clock;

use crate::support::{
    Failure, Lab, MODEL, RESEARCH_MODEL, Reply, TestResult, both_tiers, lab, question, request,
    researcher, student,
};

const MODELS: &str = "/api/gateway/v1/models";
const CHAT: &str = "/api/gateway/v1/chat/completions";

fn asking(model: &str) -> Value {
    let mut body = question("Hi");
    body["model"] = json!(model);
    body
}

fn listed(reply: &Reply) -> Result<Vec<String>, serde_json::Error> {
    Ok(reply.json()?["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|card| card["id"].as_str().map(str::to_owned))
        .collect())
}

async fn key_of(lab: &Lab, persona: Persona) -> Result<String, Failure> {
    let person = lab.enrolled(persona).await?;
    lab.key_secret(&person).await
}

#[tokio::test]
async fn a_student_key_lists_and_reaches_only_the_class_models() -> TestResult {
    let lab = lab(both_tiers()?).await?;
    let secret = key_of(&lab, Persona::Student).await?;

    let models = lab.with_key(&secret, Method::GET, MODELS, None).await?;
    let research = lab
        .with_key(&secret, Method::POST, CHAT, Some(&asking(RESEARCH_MODEL)))
        .await?;

    assert_eq!(models.status, StatusCode::OK, "{}", models.text);
    assert_eq!(listed(&models)?, [MODEL]);
    assert_eq!(research.status, StatusCode::NOT_FOUND, "{}", research.text);
    assert!(research.text.contains(RESEARCH_MODEL), "{}", research.text);
    assert!(
        research.text.contains("choose one from the model list"),
        "{}",
        research.text
    );
    Ok(())
}

#[tokio::test]
async fn a_researcher_key_lists_and_reaches_both_tiers() -> TestResult {
    let lab = lab(both_tiers()?).await?;
    let secret = key_of(&lab, Persona::Researcher).await?;

    let models = lab.with_key(&secret, Method::GET, MODELS, None).await?;
    let research = lab
        .with_key(&secret, Method::POST, CHAT, Some(&asking(RESEARCH_MODEL)))
        .await?;
    let class = lab
        .with_key(&secret, Method::POST, CHAT, Some(&asking(MODEL)))
        .await?;

    assert_eq!(models.status, StatusCode::OK, "{}", models.text);
    assert_eq!(listed(&models)?, [MODEL, RESEARCH_MODEL]);
    assert_eq!(research.status, StatusCode::OK, "{}", research.text);
    assert_eq!(class.status, StatusCode::OK, "{}", class.text);
    let rows = lab.usage_rows(2).await?;
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row.priority == "playground"));
    Ok(())
}

#[tokio::test]
async fn a_signed_in_researcher_reaches_research_models_but_a_lab_token_stays_on_the_class_tier()
-> TestResult {
    let lab = lab(both_tiers()?).await?;
    let priya = researcher();
    let token = lab.mint(&priya, "g09-class").await?;

    let signed_in = lab.ask(&priya, &asking(RESEARCH_MODEL), None).await?;
    let in_lab = lab
        .ask(&priya, &asking(RESEARCH_MODEL), Some(&token))
        .await?;
    let lab_models = lab
        .send(request(&priya, Method::GET, MODELS, None, Some(&token))?)
        .await?;

    assert_eq!(signed_in.status, StatusCode::OK, "{}", signed_in.text);
    assert_eq!(in_lab.status, StatusCode::NOT_FOUND, "{}", in_lab.text);
    assert_eq!(listed(&lab_models)?, [MODEL]);
    Ok(())
}

#[tokio::test]
async fn a_signed_in_student_sees_only_the_class_models() -> TestResult {
    let lab = lab(both_tiers()?).await?;

    let models = lab.call(&student(), Method::GET, MODELS, None).await?;

    assert_eq!(listed(&models)?, [MODEL]);
    Ok(())
}

#[tokio::test]
async fn a_key_whose_owner_lost_the_researcher_role_cannot_reach_a_research_model() -> TestResult {
    let lab = lab(both_tiers()?).await?;
    let priya = lab.enrolled(Persona::Researcher).await?;
    let secret = lab.key_secret(&priya).await?;
    roles::ensure_role(
        lab.state.db.pool(),
        studio_auth::user::UserId::from_uuid(priya.user().as_uuid()),
        Persona::Student,
        lab.clock.now(),
    )
    .await?;
    sqlx::query(
        "DELETE FROM role_assignments
          WHERE user_id = $1 AND role_id = (SELECT id FROM roles WHERE key = 'researcher')",
    )
    .bind(priya.user().as_uuid())
    .execute(lab.state.db.pool())
    .await?;

    let research = lab
        .with_key(&secret, Method::POST, CHAT, Some(&asking(RESEARCH_MODEL)))
        .await?;
    let models = lab.with_key(&secret, Method::GET, MODELS, None).await?;

    assert_eq!(research.status, StatusCode::NOT_FOUND, "{}", research.text);
    assert_eq!(listed(&models)?, [MODEL]);
    Ok(())
}

#[tokio::test]
async fn a_signed_in_researcher_with_a_made_up_bearer_sees_only_the_class_models() -> TestResult {
    let lab = lab(both_tiers()?).await?;
    let priya = researcher();
    let made_up = "rva_made_up_bearer_that_matches_no_token_or_key";

    let models = lab
        .send(request(&priya, Method::GET, MODELS, None, Some(made_up))?)
        .await?;
    let research = lab
        .ask(&priya, &asking(RESEARCH_MODEL), Some(made_up))
        .await?;

    assert_eq!(models.status, StatusCode::OK, "{}", models.text);
    assert_eq!(listed(&models)?, [MODEL]);
    assert_eq!(
        research.status,
        StatusCode::UNAUTHORIZED,
        "{}",
        research.text
    );
    assert!(
        research.text.contains("invalid_lab_token"),
        "{}",
        research.text
    );
    Ok(())
}

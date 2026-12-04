use std::error::Error;

use axum::http::{Method, StatusCode};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use studio_auth::secret::{SecretSource, SecretString};
use url::Url;

use crate::graph::FakeGraph;
use crate::support::{
    OneDrive, Person, REDIRECT, Studio, TestResult, expect, studio, studio_with, text,
};

async fn connected(studio: &Studio, person: &Person) -> Result<Url, Box<dyn Error>> {
    let started = studio
        .send(person, Method::POST, "/onedrive/connect", None)
        .await?;
    expect(&started, StatusCode::OK)?;
    let open = Url::parse(&text(&started.body["open"])?)?;
    let state = query(&open, "state")?;
    let back = studio
        .send(
            person,
            Method::GET,
            &format!("/onedrive/callback?code=good-code&state={state}"),
            None,
        )
        .await?;
    if back.location.as_deref() != Some("/datasets?onedrive=connected") {
        return Err(format!("the callback sent the person to {:?}", back.location).into());
    }
    Ok(open)
}

fn query(url: &Url, name: &str) -> Result<String, Box<dyn Error>> {
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
        .ok_or_else(|| format!("{url} has no {name}").into())
}

async fn status(studio: &Studio, person: &Person) -> Result<Value, Box<dyn Error>> {
    Ok(studio
        .send(person, Method::GET, "/onedrive", None)
        .await?
        .body)
}

async fn import(studio: &Studio, person: &Person, body: &Value) -> Result<Value, Box<dyn Error>> {
    let started = studio
        .send(person, Method::POST, "/onedrive/imports", Some(body))
        .await?;
    expect(&started, StatusCode::ACCEPTED)?;
    assert_eq!(started.body["status"], "waiting");
    studio
        .run_jobs(json!({ "import": started.body["id"] }))
        .await?;
    let listed = studio
        .send(person, Method::GET, "/onedrive/imports", None)
        .await?;
    Ok(listed.body["imports"][0].clone())
}

#[tokio::test]
async fn onedrive_is_off_without_its_section_and_waits_for_microsoft_sign_in() -> TestResult {
    let off = studio().await?;
    let person = off.student().await?;
    let graph = FakeGraph::start().await?;
    let without_entra = studio_with(OneDrive::WithoutEntra(&graph.url)).await?;
    let other = without_entra.student().await?;

    assert_eq!(status(&off, &person).await?["state"], "off");
    assert_eq!(
        status(&without_entra, &other).await?["state"],
        "needs_microsoft_sign_in"
    );
    let refused = without_entra
        .send(&other, Method::POST, "/onedrive/connect", None)
        .await?;
    expect(&refused, StatusCode::CONFLICT)?;
    Ok(())
}

#[tokio::test]
async fn connecting_uses_pkce_and_keeps_the_refresh_token_sealed() -> TestResult {
    let graph = FakeGraph::start().await?;
    let studio = studio_with(OneDrive::On(&graph.url)).await?;
    let person = studio.student().await?;

    let open = connected(&studio, &person).await?;

    assert_eq!(open.path(), "/tenant-1/oauth2/v2.0/authorize");
    assert_eq!(query(&open, "client_id")?, "studio-app");
    assert_eq!(query(&open, "scope")?, "Files.Read offline_access");
    assert_eq!(query(&open, "redirect_uri")?, REDIRECT);
    assert_eq!(query(&open, "code_challenge_method")?, "S256");
    let verifiers = graph.verifiers();
    assert_eq!(verifiers.len(), 1);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifiers[0].as_bytes()));
    assert_eq!(query(&open, "code_challenge")?, challenge);
    let now = status(&studio, &person).await?;
    assert_eq!(now["state"], "connected");
    assert_eq!(now["drive_owner"], "Diya Patel");
    let name = format!("datasets.onedrive.{}", person.id);
    let sealed: Vec<u8> = sqlx::query_scalar("SELECT sealed FROM studio_secrets WHERE name = $1")
        .bind(&name)
        .fetch_one(studio.pool())
        .await?;
    assert!(!sealed.windows(9).any(|window| window == b"refresh-1"));
    let opened = studio.secrets().await?.read(&name).await?;
    assert_eq!(opened.as_ref().map(SecretString::expose), Some("refresh-1"));
    Ok(())
}

#[tokio::test]
async fn a_sign_in_started_by_someone_else_or_refused_does_not_connect() -> TestResult {
    let graph = FakeGraph::start().await?;
    let studio = studio_with(OneDrive::On(&graph.url)).await?;
    let person = studio.student().await?;
    let intruder = studio.student().await?;
    let started = studio
        .send(&person, Method::POST, "/onedrive/connect", None)
        .await?;
    let state = query(&Url::parse(&text(&started.body["open"])?)?, "state")?;

    let stolen = studio
        .send(
            &intruder,
            Method::GET,
            &format!("/onedrive/callback?code=good-code&state={state}"),
            None,
        )
        .await?;
    let declined_start = studio
        .send(&person, Method::POST, "/onedrive/connect", None)
        .await?;
    let declined_state = query(&Url::parse(&text(&declined_start.body["open"])?)?, "state")?;
    let declined = studio
        .send(
            &person,
            Method::GET,
            &format!("/onedrive/callback?error=access_denied&state={declined_state}"),
            None,
        )
        .await?;

    assert_eq!(
        stolen.location.as_deref(),
        Some("/datasets?onedrive=expired")
    );
    assert_eq!(
        declined.location.as_deref(),
        Some("/datasets?onedrive=refused")
    );
    assert_eq!(status(&studio, &person).await?["state"], "not_connected");
    assert_eq!(status(&studio, &intruder).await?["state"], "not_connected");
    assert_eq!(graph.verifiers(), Vec::<String>::new());
    Ok(())
}

#[tokio::test]
async fn the_drive_lists_folders_first_across_pages() -> TestResult {
    let graph = FakeGraph::start().await?;
    let studio = studio_with(OneDrive::On(&graph.url)).await?;
    let person = studio.student().await?;
    connected(&studio, &person).await?;

    let listed = studio
        .send(&person, Method::GET, "/onedrive/items", None)
        .await?;

    expect(&listed, StatusCode::OK)?;
    let names: Vec<&str> = listed.body["items"]
        .as_array()
        .ok_or("no items")?
        .iter()
        .filter_map(|item| item["name"].as_str())
        .collect();
    assert_eq!(names, ["Lab data", "notes.csv", "recordings.zip"]);
    assert_eq!(listed.body["items"][0]["folder"], true);
    assert_eq!(listed.body["items"][0]["children"], 3);
    assert_eq!(graph.refreshes(), ["refresh-1"]);
    let rotated = studio
        .secrets()
        .await?
        .read(&format!("datasets.onedrive.{}", person.id))
        .await?;
    assert_eq!(
        rotated.as_ref().map(SecretString::expose),
        Some("refresh-2")
    );
    Ok(())
}

#[tokio::test]
async fn importing_a_folder_copies_its_files_into_a_private_dataset() -> TestResult {
    let graph = FakeGraph::start().await?;
    let studio = studio_with(OneDrive::On(&graph.url)).await?;
    let person = studio.student().await?;
    let classmate = studio.student().await?;
    connected(&studio, &person).await?;

    let done = import(&studio, &person, &json!({ "item_id": "lab-data" })).await?;

    assert_eq!(done["status"], "done", "{done}");
    assert_eq!(done["item_name"], "Lab data");
    let dataset = text(&done["dataset_id"])?;
    let detail = studio
        .send(&person, Method::GET, &format!("/datasets/{dataset}"), None)
        .await?;
    assert_eq!(detail.body["dataset"]["kind"], "private");
    assert_eq!(detail.body["dataset"]["files"], 2);
    assert_eq!(detail.body["dataset"]["format"], "jsonl");
    assert_eq!(detail.body["dataset"]["source"], "Copied from OneDrive");
    assert_eq!(detail.body["versions"][0]["origin"], "onedrive");
    assert_eq!(
        std::fs::read(studio.file(&dataset, 1, "more/b.jsonl"))?,
        b"{\"text\":\"two\"}\n".to_vec()
    );
    assert!(!studio.file(&dataset, 1, ".DS_Store").exists());
    assert_eq!(
        studio.visible_names(&classmate).await?,
        Vec::<String>::new()
    );
    Ok(())
}

#[tokio::test]
async fn importing_a_file_into_a_dataset_adds_a_version() -> TestResult {
    let graph = FakeGraph::start().await?;
    let studio = studio_with(OneDrive::On(&graph.url)).await?;
    let person = studio.student().await?;
    connected(&studio, &person).await?;
    let first = import(&studio, &person, &json!({ "item_id": "notes" })).await?;
    let dataset = text(&first["dataset_id"])?;

    let second = import(
        &studio,
        &person,
        &json!({ "item_id": "notes", "dataset_id": dataset }),
    )
    .await?;

    assert_eq!(second["status"], "done", "{second}");
    assert_eq!(second["dataset_id"], first["dataset_id"]);
    assert!(
        second["message"]
            .as_str()
            .is_some_and(|message| message.contains("version 2"))
    );
    assert!(studio.file(&dataset, 2, "notes.csv").exists());
    Ok(())
}

#[tokio::test]
async fn an_import_larger_than_the_space_left_fails_in_plain_words() -> TestResult {
    let graph = FakeGraph::start().await?;
    let studio = studio_with(OneDrive::On(&graph.url)).await?;
    let person = studio.student().await?;
    connected(&studio, &person).await?;

    let failed = import(&studio, &person, &json!({ "item_id": "huge" })).await?;

    assert_eq!(failed["status"], "failed");
    assert!(
        failed["message"]
            .as_str()
            .is_some_and(|message| message.contains("more space than you have left")),
        "{failed}"
    );
    assert_eq!(studio.visible_names(&person).await?, Vec::<String>::new());
    let staged: i64 = sqlx::query_scalar("SELECT count(*) FROM datasets_uploads")
        .fetch_one(studio.pool())
        .await?;
    assert_eq!(staged, 0);
    Ok(())
}

#[tokio::test]
async fn disconnecting_forgets_the_token() -> TestResult {
    let graph = FakeGraph::start().await?;
    let studio = studio_with(OneDrive::On(&graph.url)).await?;
    let person = studio.student().await?;
    connected(&studio, &person).await?;

    let gone = studio
        .send(&person, Method::DELETE, "/onedrive", None)
        .await?;

    expect(&gone, StatusCode::NO_CONTENT)?;
    assert_eq!(status(&studio, &person).await?["state"], "not_connected");
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM studio_secrets")
        .fetch_one(studio.pool())
        .await?;
    assert_eq!(left, 0);
    let listed = studio
        .send(&person, Method::GET, "/onedrive/items", None)
        .await?;
    expect(&listed, StatusCode::CONFLICT)?;
    Ok(())
}

#[tokio::test]
async fn a_revoked_connection_asks_the_person_to_connect_again() -> TestResult {
    let graph = FakeGraph::start().await?;
    let studio = studio_with(OneDrive::On(&graph.url)).await?;
    let person = studio.student().await?;
    connected(&studio, &person).await?;
    graph.revoke();

    let listed = studio
        .send(&person, Method::GET, "/onedrive/items", None)
        .await?;

    expect(&listed, StatusCode::CONFLICT)?;
    assert!(
        listed.body["message"]
            .as_str()
            .is_some_and(|message| message.contains("Connect OneDrive again"))
    );
    assert_eq!(status(&studio, &person).await?["state"], "not_connected");
    Ok(())
}

#[tokio::test]
async fn turning_onedrive_off_on_the_features_screen_stops_new_connections() -> TestResult {
    let graph = FakeGraph::start().await?;
    let studio = studio_with(OneDrive::On(&graph.url)).await?;
    let person = studio.student().await?;

    studio
        .state
        .features
        .set(&studio_datasets::ONEDRIVE, &json!(false))?;

    assert_eq!(status(&studio, &person).await?["state"], "off");
    let refused = studio
        .send(&person, Method::POST, "/onedrive/connect", None)
        .await?;
    expect(&refused, StatusCode::FORBIDDEN)?;
    let listing = studio
        .send(&person, Method::GET, "/onedrive/items", None)
        .await?;
    expect(&listing, StatusCode::FORBIDDEN)?;

    studio
        .state
        .features
        .set(&studio_datasets::ONEDRIVE, &json!(true))?;

    connected(&studio, &person).await?;
    Ok(())
}

#[tokio::test]
async fn a_connected_person_can_still_disconnect_after_onedrive_is_turned_off() -> TestResult {
    let graph = FakeGraph::start().await?;
    let studio = studio_with(OneDrive::On(&graph.url)).await?;
    let person = studio.student().await?;
    connected(&studio, &person).await?;

    studio
        .state
        .features
        .set(&studio_datasets::ONEDRIVE, &json!(false))?;

    let before = status(&studio, &person).await?;
    assert_eq!(before["state"], "off");
    assert!(before["drive_owner"].is_string());
    let gone = studio
        .send(&person, Method::DELETE, "/onedrive", None)
        .await?;
    expect(&gone, StatusCode::NO_CONTENT)?;

    let after = status(&studio, &person).await?;
    assert_eq!(after["state"], "off");
    assert!(after["drive_owner"].is_null());
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM studio_secrets")
        .fetch_one(studio.pool())
        .await?;
    assert_eq!(left, 0);
    Ok(())
}

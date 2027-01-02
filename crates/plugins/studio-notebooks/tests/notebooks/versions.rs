use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Json, Path, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Router};
use serde_json::{Value, json};
use studio_notebooks::{OPEN, VIEW_STUDENT_VERSIONS};
use studio_plugin::events::NotebookSubmitted;
use studio_plugin::{Caller, Permission, Plugin, PluginState, Routes, Scope};
use studio_ports::blobs::{BlobKey, BlobStore};
use studio_ports::roster::{BatchId, PersonId, RosterEntry};
use tokio::net::TcpListener;
use url::Url;
use uuid::Uuid;

use crate::support::{
    BATCH, Failure, OTHER_BATCH, Reply, SERVER_NOTEBOOK, Studio, TRANSFORMERS, TestResult,
    YEAR_ONE, studio, studio_with,
};

type Disk = Arc<Mutex<HashMap<String, String>>>;

fn notebook(marker: &str) -> String {
    json!({
        "nbformat": 4,
        "nbformat_minor": 5,
        "metadata": {},
        "cells": [{
            "cell_type": "code",
            "execution_count": 1,
            "metadata": {},
            "source": format!("x = '{marker}'\nprint(x)"),
            "outputs": [{"output_type": "stream", "name": "stdout", "text": format!("{marker}\n")}]
        }]
    })
    .to_string()
}

fn versions_of(lab: Uuid) -> String {
    format!("/api/notebooks/labs/{lab}/versions")
}

async fn save(studio: &Studio, note: &str, text: &str) -> Result<Reply, Failure> {
    studio
        .call(
            Method::POST,
            &versions_of(YEAR_ONE),
            Some(&json!({ "note": note, "notebook": text })),
        )
        .await
}

async fn saved(studio: &Studio, note: &str, text: &str) -> Result<String, Failure> {
    let reply = save(studio, note, text).await?;
    if reply.status != StatusCode::CREATED {
        return Err(format!("the version was not saved: {}", reply.text).into());
    }
    reply.json()?["id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "the saved version has no id".into())
}

async fn leave(studio: &Studio, text: &str) -> Result<(), Failure> {
    let reply = studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{YEAR_ONE}/stop"),
            Some(&json!({ "notebook": text })),
        )
        .await?;
    if reply.status == StatusCode::NO_CONTENT {
        Ok(())
    } else {
        Err(format!("the notebook did not stop: {}", reply.text).into())
    }
}

async fn listed_at(studio: &Studio, lab: Uuid) -> Result<Vec<Value>, Failure> {
    let reply = studio.call(Method::GET, &versions_of(lab), None).await?;
    Ok(reply.json()?["versions"]
        .as_array()
        .cloned()
        .unwrap_or_default())
}

async fn listed(studio: &Studio) -> Result<Vec<Value>, Failure> {
    listed_at(studio, YEAR_ONE).await
}

fn field<'a>(versions: &'a [Value], name: &str) -> Vec<&'a str> {
    versions
        .iter()
        .filter_map(|version| version[name].as_str())
        .collect()
}

#[tokio::test]
async fn keeps_twenty_versions_and_drops_the_oldest_automatic_ones_first() -> TestResult {
    let studio = studio(None, true).await?;

    leave(&studio, &notebook("left once")).await?;
    for number in 1..=19 {
        saved(
            &studio,
            &format!("step {number}"),
            &notebook(&format!("step {number}")),
        )
        .await?;
    }
    leave(&studio, &notebook("left twice")).await?;
    let at_the_limit = listed(&studio).await?;
    saved(&studio, "step 20", &notebook("step 20")).await?;
    saved(&studio, "step 21", &notebook("step 21")).await?;
    let versions = listed(&studio).await?;

    assert_eq!(at_the_limit.len(), 20);
    let kinds = field(&at_the_limit, "kind");
    assert_eq!(kinds.first(), Some(&"session_ended"));
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == "session_ended")
            .count(),
        1,
        "the older automatic version goes first"
    );
    assert_eq!(versions.len(), 20);
    assert!(
        field(&versions, "kind")
            .iter()
            .all(|kind| *kind == "manual")
    );
    let expected: Vec<String> = (2..=21)
        .rev()
        .map(|number| format!("step {number}"))
        .collect();
    assert_eq!(field(&versions, "note"), expected);
    let kept_files = studio
        .files
        .list(&BlobKey::new(format!(
            "notebooks/versions/{}/{YEAR_ONE}",
            studio.student.user().as_uuid()
        ))?)
        .await?;
    assert_eq!(kept_files.len(), 20);
    Ok(())
}

#[tokio::test]
async fn lists_each_lab_the_student_kept_with_its_latest_save() -> TestResult {
    let studio = studio(None, true).await?;
    let before = studio
        .call(Method::GET, "/api/notebooks/mine", None)
        .await?;
    let first = saved(&studio, "first", &notebook("first")).await?;
    let second = saved(&studio, "second", &notebook("second")).await?;
    let after = studio
        .call(Method::GET, "/api/notebooks/mine", None)
        .await?;

    assert_eq!(before.status, StatusCode::OK);
    assert_eq!(before.json()?["notebooks"], json!([]));
    let notebooks = after.json()?["notebooks"].clone();
    assert_eq!(notebooks.as_array().map(Vec::len), Some(1));
    assert_eq!(notebooks[0]["lab_id"], json!(YEAR_ONE.to_string()));
    assert_eq!(notebooks[0]["versions"], json!(2));
    assert!(notebooks[0]["lab_title"].is_string());
    assert!(notebooks[0]["saved_at"].is_string());
    assert_eq!(notebooks[0]["latest_version"], json!(second));
    assert_eq!(notebooks[0]["previous_version"], json!(first));
    Ok(())
}

#[tokio::test]
async fn refuses_a_snapshot_over_twenty_megabytes_in_plain_words() -> TestResult {
    let studio = studio(None, true).await?;
    let huge = notebook(&"a".repeat(21 * 1024 * 1024));

    let reply = save(&studio, "big", &huge).await?;

    assert_eq!(reply.status, StatusCode::PAYLOAD_TOO_LARGE);
    let problem = reply.json()?;
    assert_eq!(problem["code"], "notebook_too_large");
    assert!(
        problem["message"]
            .as_str()
            .is_some_and(|message| message.starts_with("This notebook is bigger than 20 MB"))
    );
    assert_eq!(listed(&studio).await?.len(), 0);
    Ok(())
}

#[tokio::test]
async fn refuses_a_note_that_is_too_long_and_a_file_that_is_not_a_notebook() -> TestResult {
    let studio = studio(None, true).await?;

    let long = save(&studio, &"n".repeat(201), &notebook("x")).await?;
    let broken = save(&studio, "", "not a notebook").await?;

    assert_eq!(long.json()?["code"], "note_too_long");
    assert_eq!(broken.json()?["code"], "not_a_notebook");
    Ok(())
}

#[tokio::test]
async fn keeps_one_automatic_version_when_nothing_changed() -> TestResult {
    let studio = studio(None, true).await?;

    leave(&studio, &notebook("same")).await?;
    leave(&studio, &notebook("same")).await?;
    let quiet = studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{YEAR_ONE}/stop"),
            None,
        )
        .await?;

    assert_eq!(quiet.status, StatusCode::NO_CONTENT);
    let versions = listed(&studio).await?;
    assert_eq!(field(&versions, "kind"), ["session_ended"]);
    assert_eq!(versions[0]["automatic"], true);
    Ok(())
}

#[tokio::test]
async fn opens_a_version_read_only_and_compares_two_cell_by_cell() -> TestResult {
    let studio = studio(None, true).await?;
    let first = saved(&studio, "first try", &notebook("one")).await?;
    let second = saved(&studio, "", &notebook("two")).await?;

    let page = studio
        .call(
            Method::GET,
            &format!("{}/{first}", versions_of(YEAR_ONE)),
            None,
        )
        .await?
        .json()?;
    let comparison = studio
        .call(
            Method::GET,
            &format!(
                "{}/compare?older={first}&newer={second}",
                versions_of(YEAR_ONE)
            ),
            None,
        )
        .await?
        .json()?;

    assert_eq!(page["version"]["note"], "first try");
    assert_eq!(page["cells"][0]["source"], "x = 'one'\nprint(x)");
    assert_eq!(page["cells"][0]["outputs"][0]["text"], "one\n");
    let cell = &comparison["cells"][0];
    assert_eq!(cell["change"], "changed");
    let lines: Vec<(String, String)> = cell["source"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|line| {
            (
                line["change"].as_str().unwrap_or_default().to_owned(),
                line["text"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        lines,
        [
            ("removed".to_owned(), "x = 'one'".to_owned()),
            ("added".to_owned(), "x = 'two'".to_owned()),
            ("same".to_owned(), "print(x)".to_owned()),
        ]
    );
    assert_eq!(cell["outputs"][0]["change"], "removed");
    Ok(())
}

#[tokio::test]
async fn restores_a_browser_version_after_saving_the_current_notebook() -> TestResult {
    let studio = studio(None, true).await?;
    let first = saved(&studio, "works", &notebook("good")).await?;
    let restore = format!("{}/{first}/restore", versions_of(YEAR_ONE));

    let reply = studio
        .call(
            Method::POST,
            &restore,
            Some(&json!({ "notebook": notebook("broken") })),
        )
        .await?;
    let without_current = studio
        .call(Method::POST, &restore, Some(&json!({})))
        .await?;

    assert_eq!(reply.status, StatusCode::OK);
    let restored = reply.json()?;
    assert_eq!(restored["notebook"], notebook("good"));
    assert_eq!(restored["file_name"], "intro.ipynb");
    assert_eq!(restored["version"]["id"], first.as_str());
    assert_eq!(restored["saved_current"]["kind"], "before_restore");
    let versions = listed(&studio).await?;
    assert_eq!(field(&versions, "kind"), ["before_restore", "manual"]);
    let kept = studio
        .call(
            Method::GET,
            &format!("{}/{}", versions_of(YEAR_ONE), field(&versions, "id")[0]),
            None,
        )
        .await?
        .json()?;
    assert_eq!(kept["cells"][0]["source"], "x = 'broken'\nprint(x)");
    assert_eq!(without_current.status, StatusCode::CONFLICT);
    assert_eq!(without_current.json()?["code"], "notebook_not_running");
    Ok(())
}

async fn read_file(
    Extension(disk): Extension<Disk>,
    Path((_, path)): Path<(String, String)>,
) -> Response {
    let text = disk.lock().ok().and_then(|disk| disk.get(&path).cloned());
    match text {
        Some(text) => {
            Json(json!({ "type": "file", "format": "text", "content": text })).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn write_file(
    Extension(disk): Extension<Disk>,
    Path((_, path)): Path<(String, String)>,
    Json(model): Json<Value>,
) -> StatusCode {
    let (Some(text), Ok(mut disk)) = (model["content"].as_str(), disk.lock()) else {
        return StatusCode::BAD_REQUEST;
    };
    disk.insert(path, text.to_owned());
    StatusCode::OK
}

async fn notebook_server(disk: Disk) -> Result<Url, Failure> {
    let app = Router::new()
        .route(
            "/jupyter/user/{name}/api/contents/{*path}",
            get(read_file).put(write_file),
        )
        .layer(Extension(disk));
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    tokio::spawn(async move { axum::serve(listener, app).await });
    Ok(Url::parse(&format!("http://{address}/jupyter/"))?)
}

fn put_on_disk(disk: &Disk, path: &str, text: String) {
    if let Ok(mut files) = disk.lock() {
        files.insert(path.to_owned(), text);
    }
}

fn on_disk(disk: &Disk, path: &str) -> Option<String> {
    disk.lock().ok().and_then(|disk| disk.get(path).cloned())
}

#[tokio::test]
async fn saves_and_restores_a_server_notebook_through_the_notebook_server() -> TestResult {
    let disk: Disk = Arc::default();
    let studio = studio(Some(notebook_server(disk.clone()).await?), true).await?;
    let path = format!("labs/{TRANSFORMERS}/{SERVER_NOTEBOOK}");
    let versions = versions_of(TRANSFORMERS);

    let before_start = studio
        .call(Method::POST, &versions, Some(&json!({ "note": "early" })))
        .await?;
    studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{TRANSFORMERS}/start"),
            None,
        )
        .await?;
    put_on_disk(&disk, &path, notebook("trained"));
    let saved = studio
        .call(Method::POST, &versions, Some(&json!({ "note": "trained" })))
        .await?
        .json()?;
    put_on_disk(&disk, &path, notebook("overwritten"));
    let restored = studio
        .call(
            Method::POST,
            &format!(
                "{versions}/{}/restore",
                saved["id"].as_str().unwrap_or_default()
            ),
            Some(&json!({})),
        )
        .await?;
    let restored_text = on_disk(&disk, &path);
    put_on_disk(&disk, &path, notebook("after class"));
    studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{TRANSFORMERS}/stop"),
            None,
        )
        .await?;
    let kinds: Vec<String> = field(&listed_at(&studio, TRANSFORMERS).await?, "kind")
        .into_iter()
        .map(str::to_owned)
        .collect();

    assert_eq!(before_start.status, StatusCode::CONFLICT);
    assert_eq!(before_start.json()?["code"], "notebook_not_running");
    assert_eq!(saved["kind"], "manual");
    assert_eq!(saved["file_name"], SERVER_NOTEBOOK);
    assert_eq!(restored.status, StatusCode::OK);
    let restored = restored.json()?;
    assert_eq!(restored["notebook"], Value::Null);
    assert_eq!(restored["saved_current"]["kind"], "before_restore");
    assert_eq!(restored_text, Some(notebook("trained")));
    assert_eq!(kinds, ["session_ended", "before_restore", "manual"]);
    Ok(())
}

fn enrol(studio: &Studio, batch: Uuid, student: &Caller, name: &str) {
    studio.roster.enrol(
        BatchId::from_uuid(batch),
        RosterEntry {
            roll_number: "R1".to_owned(),
            display_name: name.to_owned(),
            email: "student@example.org".to_owned(),
            person: Some(PersonId::from_uuid(student.user().as_uuid())),
        },
    );
}

fn of_student(studio: &Studio) -> String {
    format!(
        "/api/notebooks/labs/{YEAR_ONE}/students/{}/versions",
        studio.student.user().as_uuid()
    )
}

#[tokio::test]
async fn lets_a_teacher_of_the_batch_read_a_students_versions_but_not_restore_them() -> TestResult {
    let studio = studio(None, true).await?;
    enrol(&studio, BATCH, &studio.student, "Asha Rao");
    let version = saved(&studio, "ready for review", &notebook("mine")).await?;
    let teacher = studio
        .person("Prof. Iyer", [])
        .await?
        .granted_on(VIEW_STUDENT_VERSIONS, Scope::Batch(BATCH));
    let teacher_with_notebooks = studio
        .person("Prof. Rao", [OPEN])
        .await?
        .granted_on(VIEW_STUDENT_VERSIONS, Scope::Batch(BATCH));
    let restore = format!("{}/{version}/restore", versions_of(YEAR_ONE));

    let list = studio
        .call_as(&teacher, Method::GET, &of_student(&studio), None)
        .await?;
    let page = studio
        .call_as(
            &teacher,
            Method::GET,
            &format!("{}/{version}", of_student(&studio)),
            None,
        )
        .await?;
    let refused = studio
        .call_as(&teacher, Method::POST, &restore, Some(&json!({})))
        .await?;
    let not_theirs = studio
        .call_as(
            &teacher_with_notebooks,
            Method::POST,
            &restore,
            Some(&json!({ "notebook": notebook("teacher") })),
        )
        .await?;

    assert_eq!(list.status, StatusCode::OK);
    let list = list.json()?;
    assert_eq!(list["student_name"], "Asha Rao");
    assert_eq!(list["versions"][0]["note"], "ready for review");
    assert_eq!(page.status, StatusCode::OK);
    assert_eq!(page.json()?["cells"][0]["source"], "x = 'mine'\nprint(x)");
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(not_theirs.status, StatusCode::NOT_FOUND);
    assert_eq!(not_theirs.json()?["code"], "version_not_found");
    assert_eq!(field(&listed(&studio).await?, "kind"), ["manual"]);
    Ok(())
}

#[tokio::test]
async fn hides_versions_from_other_batches_teachers_and_other_students() -> TestResult {
    let studio = studio(None, true).await?;
    enrol(&studio, BATCH, &studio.student, "Asha Rao");
    let version = saved(&studio, "", &notebook("private")).await?;
    let other_teacher = studio
        .person("Prof. Menon", [])
        .await?
        .granted_on(VIEW_STUDENT_VERSIONS, Scope::Batch(OTHER_BATCH));
    let classmate = studio.person("Ravi Kumar", [OPEN]).await?;
    let faculty = studio.person("Prof. Shah", [VIEW_STUDENT_VERSIONS]).await?;
    let outsider = studio.person("Neha Das", [OPEN]).await?;
    enrol(&studio, OTHER_BATCH, &outsider, "Neha Das");

    let other = studio
        .call_as(&other_teacher, Method::GET, &of_student(&studio), None)
        .await?;
    let peeking = studio
        .call_as(
            &classmate,
            Method::GET,
            &format!("{}/{version}", versions_of(YEAR_ONE)),
            None,
        )
        .await?;
    let everywhere = studio
        .call_as(&faculty, Method::GET, &of_student(&studio), None)
        .await?;
    let not_taking = studio
        .call_as(
            &faculty,
            Method::GET,
            &format!(
                "/api/notebooks/labs/{YEAR_ONE}/students/{}/versions",
                outsider.user().as_uuid()
            ),
            None,
        )
        .await?;

    assert_eq!(other.status, StatusCode::NOT_FOUND);
    assert_eq!(other.json()?["code"], "not_your_student");
    assert_eq!(peeking.status, StatusCode::NOT_FOUND);
    assert_eq!(peeking.json()?["code"], "version_not_found");
    assert_eq!(everywhere.status, StatusCode::OK);
    assert_eq!(not_taking.status, StatusCode::NOT_FOUND);
    Ok(())
}

const SUBMIT: Permission = Permission::new("submitter.submit");

struct Submitter;

async fn submitted(
    State(state): State<PluginState>,
    caller: Caller,
    Json(key): Json<String>,
) -> StatusCode {
    state.publish(&NotebookSubmitted {
        student: caller.user(),
        lab: YEAR_ONE,
        notebook_key: key,
    });
    StatusCode::NO_CONTENT
}

impl Plugin for Submitter {
    fn id(&self) -> &'static str {
        "submitter"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[SUBMIT]
    }

    fn routes(&self) -> Routes {
        Routes::new().route("/submit", SUBMIT, post(submitted))
    }
}

#[tokio::test]
async fn keeps_a_submitted_notebook_as_an_automatic_version() -> TestResult {
    let studio = studio_with(None, true, vec![Box::new(Submitter)]).await?;
    let key = BlobKey::new("grading/submissions/s1/submitted.ipynb")?;
    studio
        .files
        .put(&key, notebook("handed in").into_bytes())
        .await?;
    let submitter = studio
        .student
        .clone()
        .granted_on(SUBMIT, Scope::Batch(BATCH));

    let reply = studio
        .call_as(
            &submitter,
            Method::POST,
            "/api/submitter/submit",
            Some(&json!(key.as_str())),
        )
        .await?;
    let mut versions = Vec::new();
    for _ in 0..50 {
        versions = listed(&studio).await?;
        if !versions.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    assert_eq!(field(&versions, "kind"), ["submitted"]);
    assert_eq!(field(&versions, "file_name"), ["intro.ipynb"]);
    assert_eq!(versions[0]["automatic"], true);
    Ok(())
}

async fn autosave(studio: &Studio, text: &str) -> Result<Reply, Failure> {
    studio
        .call(
            Method::POST,
            &versions_of(YEAR_ONE),
            Some(&json!({ "notebook": text, "automatic": true })),
        )
        .await
}

#[tokio::test]
async fn automatic_saves_never_push_out_the_latest_hand_in_or_the_students_own_saves() -> TestResult
{
    let studio = studio_with(None, true, vec![Box::new(Submitter)]).await?;
    saved(&studio, "mine", &notebook("mine")).await?;
    let key = BlobKey::new("grading/submissions/s1/submitted.ipynb")?;
    studio
        .files
        .put(&key, notebook("handed in").into_bytes())
        .await?;
    let submitter = studio
        .student
        .clone()
        .granted_on(SUBMIT, Scope::Batch(BATCH));
    studio
        .call_as(
            &submitter,
            Method::POST,
            "/api/submitter/submit",
            Some(&json!(key.as_str())),
        )
        .await?;
    for _ in 0..50 {
        if listed(&studio).await?.len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    for number in 1..=25 {
        let reply = autosave(&studio, &notebook(&format!("auto {number}"))).await?;
        assert_eq!(reply.status, StatusCode::CREATED);
        assert_eq!(reply.json()?["automatic"], true);
    }

    let versions = listed(&studio).await?;
    assert_eq!(versions.len(), 20);
    let kinds = field(&versions, "kind");
    assert!(kinds.contains(&"submitted"), "{kinds:?}");
    assert!(field(&versions, "note").contains(&"mine"));
    Ok(())
}

#[tokio::test]
async fn a_save_identical_to_the_newest_is_answered_without_storing_it_again() -> TestResult {
    let studio = studio(None, true).await?;
    let first = autosave(&studio, &notebook("same")).await?;
    let again = autosave(&studio, &notebook("same")).await?;
    let by_hand = save(&studio, "before the exam", &notebook("same")).await?;
    let after = autosave(&studio, &notebook("same")).await?;
    let versions = listed(&studio).await?;

    assert_eq!(first.status, StatusCode::CREATED);
    for reply in [&again, &by_hand, &after] {
        assert_eq!(reply.status, StatusCode::OK);
        assert_eq!(reply.json()?["id"], first.json()?["id"]);
    }
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0]["note"], "before the exam");
    assert_eq!(versions[0]["automatic"], false);
    Ok(())
}

#[tokio::test]
async fn a_learner_whose_batch_does_not_take_the_lab_cannot_open_its_notebook() -> TestResult {
    let studio = studio(None, true).await?;
    let learner = [OPEN, Permission::new("labs.open")];
    let (inside, outside) = (
        studio.person("Meera Iyer", learner).await?,
        studio.person("Left Early", learner).await?,
    );
    studio.roster.enrol(
        BatchId::from_uuid(BATCH),
        RosterEntry {
            roll_number: "R1".to_owned(),
            display_name: "Meera Iyer".to_owned(),
            email: "meera.iyer@example.edu".to_owned(),
            person: Some(PersonId::from_uuid(inside.user().as_uuid())),
        },
    );
    let page = format!("/api/notebooks/labs/{YEAR_ONE}");

    let opened = studio.call_as(&inside, Method::GET, &page, None).await?;
    let refused = studio.call_as(&outside, Method::GET, &page, None).await?;

    assert_eq!(opened.status, StatusCode::OK, "{}", opened.text);
    assert_eq!(refused.status, StatusCode::NOT_FOUND, "{}", refused.text);
    Ok(())
}

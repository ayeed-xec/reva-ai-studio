use std::error::Error;
use std::path::{Path, PathBuf};

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona;
use studio_ports::blobs::{BlobKey, BlobStore};
use studio_ports::datasets::DatasetSlug;
use uuid::Uuid;

use crate::support::{Answer, Host, Session, TestResult, titles};

const SOLUTION_MARKER: &str = "SAMPLE-SOLUTION-MARKER";
const CHECKS_MARKER: &str = "SAMPLE-CHECKS-MARKER";

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sample-library")
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0_u32, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            if crc & 1 == 1 {
                0xedb8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            }
        })
    })
}

fn zipped(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut archive = Vec::new();
    let mut directory = Vec::new();
    for (name, bytes) in files {
        let offset = u32::try_from(archive.len())?.to_le_bytes();
        let size = u32::try_from(bytes.len())?.to_le_bytes();
        let name_length = u16::try_from(name.len())?.to_le_bytes();
        let crc = crc32(bytes).to_le_bytes();
        archive.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        archive.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        archive.extend_from_slice(&crc);
        archive.extend_from_slice(&size);
        archive.extend_from_slice(&size);
        archive.extend_from_slice(&name_length);
        archive.extend_from_slice(&[0, 0]);
        archive.extend_from_slice(name.as_bytes());
        archive.extend_from_slice(bytes);
        directory.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        directory.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        directory.extend_from_slice(&crc);
        directory.extend_from_slice(&size);
        directory.extend_from_slice(&size);
        directory.extend_from_slice(&name_length);
        directory.extend_from_slice(&[0; 12]);
        directory.extend_from_slice(&offset);
        directory.extend_from_slice(name.as_bytes());
    }
    let count = u16::try_from(files.len())?.to_le_bytes();
    let directory_at = u32::try_from(archive.len())?.to_le_bytes();
    let directory_size = u32::try_from(directory.len())?.to_le_bytes();
    archive.extend_from_slice(&directory);
    archive.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    archive.extend_from_slice(&[0, 0, 0, 0]);
    archive.extend_from_slice(&count);
    archive.extend_from_slice(&count);
    archive.extend_from_slice(&directory_size);
    archive.extend_from_slice(&directory_at);
    archive.extend_from_slice(&[0, 0]);
    Ok(archive)
}

struct Bundle {
    files: Vec<(String, Vec<u8>)>,
}

impl Bundle {
    fn sample() -> Result<Self, Box<dyn Error>> {
        let root = fixture();
        let mut files = Vec::new();
        let mut folders = vec![root.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder)? {
                let path = entry?.path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    let name = path
                        .strip_prefix(&root)?
                        .to_str()
                        .ok_or("a fixture path is not text")?
                        .replace('\\', "/");
                    files.push((name, std::fs::read(&path)?));
                }
            }
        }
        files.sort();
        Ok(Self { files })
    }

    fn manifest(&mut self, lab: &str, edit: impl FnOnce(&mut Value)) -> TestResult {
        let name = format!("{lab}/manifest.json");
        let file = self
            .files
            .iter_mut()
            .find(|(path, _)| *path == name)
            .ok_or("no such manifest")?;
        let mut manifest: Value = serde_json::from_slice(&file.1)?;
        edit(&mut manifest);
        file.1 = serde_json::to_vec_pretty(&manifest)?;
        Ok(())
    }

    fn add(&mut self, path: &str, bytes: &[u8]) {
        self.files.push((path.to_owned(), bytes.to_vec()));
    }

    fn zip(&self) -> Result<Vec<u8>, Box<dyn Error>> {
        zipped(&self.files)
    }
}

struct People {
    admin: Session,
    faculty: Session,
    student: Session,
}

async fn people(host: &Host) -> Result<People, Box<dyn Error>> {
    Ok(People {
        admin: host.sign_in(Persona::Admin, "Library Admin").await?,
        faculty: host.sign_in(Persona::Faculty, "Asha Rao").await?,
        student: host.sign_in(Persona::Student, "Diya Patel").await?,
    })
}

async fn upload(host: &Host, admin: &Session, bundle: &Bundle) -> Result<Answer, Box<dyn Error>> {
    let answer = host
        .post_bytes(admin, "/library/bundles?name=sample.zip", bundle.zip()?)
        .await?;
    if answer.status != StatusCode::CREATED {
        return Err(format!("uploading answered {}: {}", answer.status, answer.body).into());
    }
    Ok(answer)
}

async fn use_lab(
    host: &Host,
    faculty: &Session,
    (id, version): (&str, u32),
    slug: &str,
) -> Result<String, Box<dyn Error>> {
    let answer = host
        .send(
            faculty,
            Method::POST,
            &format!("/library/labs/{id}/versions/{version}/use"),
            Some(json!({ "slug": slug, "title": "Sorting tiny shapes" })),
        )
        .await?;
    if answer.status != StatusCode::CREATED {
        return Err(format!("using {id} answered {}: {}", answer.status, answer.body).into());
    }
    Ok(answer.text("id"))
}

fn pairs(answer: &Answer, list: &str) -> Vec<(String, u64)> {
    answer.body[list]
        .as_array()
        .into_iter()
        .flatten()
        .map(|lab| {
            (
                lab["id"].as_str().unwrap_or_default().to_owned(),
                lab["version"].as_u64().unwrap_or_default(),
            )
        })
        .collect()
}

fn pair(id: &str, version: u64) -> (String, u64) {
    (id.to_owned(), version)
}

fn leaks(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    text.contains(SOLUTION_MARKER) || text.contains(CHECKS_MARKER)
}

#[tokio::test]
async fn only_admins_upload_and_every_upload_is_audited() -> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    let bundle = Bundle::sample()?;

    for session in [&people.student, &people.faculty] {
        let refused = host
            .post_bytes(session, "/library/bundles", bundle.zip()?)
            .await?;
        let hiding = host
            .send(
                session,
                Method::PUT,
                "/library/labs/DEMO-CPU-01/hidden",
                Some(json!({ "hidden": true })),
            )
            .await?;
        let history = host
            .send(session, Method::GET, "/library/bundles", None)
            .await?;
        assert_eq!(refused.status, StatusCode::FORBIDDEN);
        assert_eq!(hiding.status, StatusCode::FORBIDDEN);
        assert_eq!(history.status, StatusCode::FORBIDDEN);
    }
    let report = upload(&host, &people.admin, &bundle).await?;
    let history = host
        .send(&people.admin, Method::GET, "/library/bundles", None)
        .await?;
    let mut audited: Vec<(Option<Uuid>, Option<i16>)> = sqlx::query_as(
        "SELECT actor_id, status FROM audit_events WHERE method = 'POST' AND path = '/api/labs/library/bundles'",
    )
    .fetch_all(host.pool())
    .await?;
    audited.sort_by_key(|(_, status)| *status);

    assert_eq!(
        pairs(&report, "added"),
        [pair("DEMO-CPU-01", 1), pair("DEMO-GPU-02", 1)]
    );
    assert_eq!(report.body["file_name"], "sample.zip");
    assert_eq!(history.body["uploads"][0]["file_name"], "sample.zip");
    assert_eq!(history.body["uploads"][0]["uploaded_by"], "Library Admin");
    assert_eq!(history.body["uploads"][0]["added"], 2);
    assert_eq!(audited.len(), 3);
    assert_eq!(audited[0], (Some(people.admin.id), Some(201)));
    assert!(
        audited[1..]
            .iter()
            .all(|(actor, status)| *status == Some(403) && *actor != Some(people.admin.id))
    );
    Ok(())
}

#[tokio::test]
async fn faculty_and_admins_browse_and_students_do_not() -> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    upload(&host, &people.admin, &Bundle::sample()?).await?;

    for uri in [
        "/library/labs",
        "/library/labs/DEMO-CPU-01/versions/1",
        "/library/labs/DEMO-CPU-01/compare?from=1&to=1",
    ] {
        let (status, bytes) = host.raw(&people.student, uri).await?;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
        assert!(!leaks(&bytes));
    }
    let student_use = host
        .send(
            &people.student,
            Method::POST,
            "/library/labs/DEMO-CPU-01/versions/1/use",
            Some(json!({ "slug": "S1", "title": "Mine" })),
        )
        .await?;
    let faculty_list = host
        .send(&people.faculty, Method::GET, "/library/labs", None)
        .await?;
    let admin_list = host
        .send(&people.admin, Method::GET, "/library/labs", None)
        .await?;

    assert_eq!(student_use.status, StatusCode::FORBIDDEN);
    assert_eq!(faculty_list.status, StatusCode::OK);
    assert_eq!(admin_list.status, StatusCode::OK);
    assert_eq!(
        titles(&faculty_list, "labs", "id"),
        ["DEMO-CPU-01", "DEMO-GPU-02"]
    );
    assert_eq!(
        faculty_list.body["facets"],
        json!({
            "courses": ["DEMO101", "DEMO301"],
            "years": [2, 3],
            "tracks": ["cpu", "gpu"],
            "domains": ["Computer vision", "Language"],
            "levels": ["Advanced", "Beginner"],
        })
    );
    assert!(!leaks(faculty_list.body.to_string().as_bytes()));
    Ok(())
}

#[tokio::test]
async fn filters_and_search_narrow_the_library() -> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    upload(&host, &people.admin, &Bundle::sample()?).await?;

    for (query, expected) in [
        ("track=gpu", vec!["DEMO-GPU-02"]),
        ("course=demo101", vec!["DEMO-CPU-01"]),
        ("year=3", vec!["DEMO-GPU-02"]),
        (
            "domain=Computer%20vision&level=beginner",
            vec!["DEMO-CPU-01"],
        ),
        ("q=shapes", vec!["DEMO-CPU-01"]),
        ("q=shapes&track=gpu", vec![]),
        ("course=&q=", vec!["DEMO-CPU-01", "DEMO-GPU-02"]),
    ] {
        let found = host
            .send(
                &people.faculty,
                Method::GET,
                &format!("/library/labs?{query}"),
                None,
            )
            .await?;
        assert_eq!(found.status, StatusCode::OK, "{query}: {}", found.body);
        assert_eq!(titles(&found, "labs", "id"), expected, "{query}");
        assert_eq!(found.body["facets"]["years"], json!([2, 3]), "{query}");
    }
    Ok(())
}

#[tokio::test]
async fn the_preview_shows_the_manifest_and_starter_but_never_the_solution() -> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    upload(&host, &people.admin, &Bundle::sample()?).await?;

    let preview = host
        .send(
            &people.faculty,
            Method::GET,
            "/library/labs/DEMO-CPU-01/versions/1",
            None,
        )
        .await?;
    let planned = host
        .send(
            &people.faculty,
            Method::GET,
            "/library/labs/DEMO-GPU-02/versions/1",
            None,
        )
        .await?;
    let missing = host
        .send(
            &people.faculty,
            Method::GET,
            "/library/labs/DEMO-CPU-01/versions/9",
            None,
        )
        .await?;

    assert_eq!(preview.status, StatusCode::OK, "{}", preview.body);
    assert_eq!(preview.body["manifest"]["track"], "cpu");
    assert_eq!(
        preview.body["manifest"]["dataset"]["library_slug"],
        "tiny-shapes"
    );
    assert_eq!(preview.body["manifest"]["assessment"][1]["points"], 6);
    assert_eq!(
        preview.body["starter"]["cells"][0]["source"],
        "# Sorting tiny shapes\n\nFill in the **TODO** cells."
    );
    assert_eq!(preview.body["starter"]["cells"][1]["kind"], "code");
    assert_eq!(preview.body["has_solution"], true);
    assert_eq!(preview.body["has_checks"], true);
    assert_eq!(preview.body["versions"], json!([1]));
    assert!(!leaks(preview.body.to_string().as_bytes()));
    assert_eq!(planned.status, StatusCode::OK, "{}", planned.body);
    assert_eq!(planned.body["starter"], Value::Null);
    assert_eq!(planned.body["manifest"]["status"], "planned");
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test]
async fn a_bad_bundle_names_each_bad_lab_and_adds_nothing() -> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    let mut bundle = Bundle::sample()?;
    bundle.manifest("DEMO-CPU-01", |manifest| {
        manifest["assessment"] = json!([{ "criterion": "Everything", "points": 7 }]);
    })?;
    bundle.add("DEMO-GPU-02/starter.ipynb", b"{}");

    let refused = host
        .post_bytes(&people.admin, "/library/bundles", bundle.zip()?)
        .await?;
    let not_zip = host
        .post_bytes(&people.admin, "/library/bundles", b"hello".to_vec())
        .await?;
    let listed = host
        .send(&people.admin, Method::GET, "/library/labs", None)
        .await?;
    let history = host
        .send(&people.admin, Method::GET, "/library/bundles", None)
        .await?;
    let stored = host.files.list(&BlobKey::new("library")?).await?;

    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.body["code"], "bundle_invalid");
    assert_eq!(
        refused.body["problems"],
        json!([
            { "lab": "DEMO-CPU-01", "message": "The assessment in manifest.json awards 7 marks; it must add up to 10." },
            { "lab": "DEMO-GPU-02", "message": "A planned lab has a manifest only. Remove its notebooks and checks, or set status to ready." },
        ])
    );
    assert_eq!(not_zip.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(not_zip.body["problems"][0]["lab"], Value::Null);
    assert_eq!(titles(&listed, "labs", "id"), Vec::<String>::new());
    assert_eq!(history.body["uploads"], json!([]));
    assert_eq!(stored, Vec::<BlobKey>::new());
    Ok(())
}

#[tokio::test]
async fn a_higher_version_is_added_and_the_copied_lab_is_told_without_changing() -> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    let mut bundle = Bundle::sample()?;
    upload(&host, &people.admin, &bundle).await?;
    let lab = use_lab(&host, &people.faculty, ("DEMO-CPU-01", 1), "SHAPES").await?;
    let before = host
        .send(&people.faculty, Method::GET, &format!("/labs/{lab}"), None)
        .await?;

    let again = upload(&host, &people.admin, &bundle).await?;
    bundle.manifest("DEMO-CPU-01", |manifest| {
        manifest["objective"] = json!("Sort shapes, then explain one mistake.");
    })?;
    let clashing = host
        .post_bytes(&people.admin, "/library/bundles", bundle.zip()?)
        .await?;
    bundle.manifest("DEMO-CPU-01", |manifest| manifest["version"] = json!(2))?;
    let newer = upload(&host, &people.admin, &bundle).await?;
    let after = host
        .send(&people.faculty, Method::GET, &format!("/labs/{lab}"), None)
        .await?;
    let compared = host
        .send(
            &people.faculty,
            Method::GET,
            "/library/labs/DEMO-CPU-01/compare?from=1&to=2",
            None,
        )
        .await?;
    bundle.manifest("DEMO-CPU-01", |manifest| manifest["version"] = json!(1))?;
    let older = host
        .post_bytes(&people.admin, "/library/bundles", bundle.zip()?)
        .await?;

    assert_eq!(before.status, StatusCode::OK, "{}", before.body);
    assert_eq!(
        before.body["library"],
        json!({ "id": "DEMO-CPU-01", "version": 1, "latest_version": 1, "title": "Sorting tiny shapes" })
    );
    assert_eq!(pairs(&again, "added"), Vec::<(String, u64)>::new());
    assert_eq!(
        pairs(&again, "unchanged"),
        [pair("DEMO-CPU-01", 1), pair("DEMO-GPU-02", 1)]
    );
    assert_eq!(clashing.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        clashing.body["problems"],
        json!([{
            "lab": "DEMO-CPU-01",
            "message": "Version 1 of DEMO-CPU-01 is already in the library with different files. Raise the version in manifest.json to add the change.",
        }])
    );
    assert_eq!(pairs(&newer, "added"), [pair("DEMO-CPU-01", 2)]);
    assert_eq!(pairs(&newer, "unchanged"), [pair("DEMO-GPU-02", 1)]);
    assert_eq!(after.body["library"]["version"], 1);
    assert_eq!(after.body["library"]["latest_version"], 2);
    assert_eq!(after.body["summary"], before.body["summary"]);
    assert_eq!(after.body["versions"], before.body["versions"]);
    assert_eq!(compared.status, StatusCode::OK, "{}", compared.body);
    assert_eq!(
        compared.body["changes"],
        json!([{
            "field": "Objective",
            "before": "Sort small drawings of shapes into circles and squares.",
            "after": "Sort shapes, then explain one mistake.",
        }])
    );
    assert_eq!(compared.body["starter_changed"], false);
    assert_eq!(compared.body["solution_changed"], false);
    assert_eq!(compared.body["checks_changed"], false);
    assert_eq!(older.status, StatusCode::UNPROCESSABLE_ENTITY);
    Ok(())
}

#[tokio::test]
async fn planned_labs_are_visible_but_cannot_be_used() -> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    upload(&host, &people.admin, &Bundle::sample()?).await?;

    let refused = host
        .send(
            &people.faculty,
            Method::POST,
            "/library/labs/DEMO-GPU-02/versions/1/use",
            Some(json!({ "slug": "LATER", "title": "Later" })),
        )
        .await?;
    let mine = host
        .send(&people.faculty, Method::GET, "/labs", None)
        .await?;

    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.body["code"], "library_lab_planned");
    assert_eq!(titles(&mine, "labs", "slug"), Vec::<String>::new());
    Ok(())
}

#[tokio::test]
async fn a_hidden_lab_leaves_the_faculty_library_but_admins_still_see_it() -> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    upload(&host, &people.admin, &Bundle::sample()?).await?;

    let hidden = host
        .send(
            &people.admin,
            Method::PUT,
            "/library/labs/DEMO-CPU-01/hidden",
            Some(json!({ "hidden": true })),
        )
        .await?;
    let faculty_list = host
        .send(&people.faculty, Method::GET, "/library/labs", None)
        .await?;
    let admin_list = host
        .send(&people.admin, Method::GET, "/library/labs", None)
        .await?;
    let preview = host
        .send(
            &people.faculty,
            Method::GET,
            "/library/labs/DEMO-CPU-01/versions/1",
            None,
        )
        .await?;
    let used = host
        .send(
            &people.faculty,
            Method::POST,
            "/library/labs/DEMO-CPU-01/versions/1/use",
            Some(json!({ "slug": "SHAPES", "title": "Shapes" })),
        )
        .await?;
    let missing = host
        .send(
            &people.admin,
            Method::PUT,
            "/library/labs/NOPE/hidden",
            Some(json!({ "hidden": true })),
        )
        .await?;
    let shown = host
        .send(
            &people.admin,
            Method::PUT,
            "/library/labs/DEMO-CPU-01/hidden",
            Some(json!({ "hidden": false })),
        )
        .await?;
    let back = host
        .send(&people.faculty, Method::GET, "/library/labs", None)
        .await?;

    assert_eq!(hidden.status, StatusCode::NO_CONTENT);
    assert_eq!(titles(&faculty_list, "labs", "id"), ["DEMO-GPU-02"]);
    assert_eq!(
        titles(&admin_list, "labs", "id"),
        ["DEMO-CPU-01", "DEMO-GPU-02"]
    );
    assert_eq!(admin_list.body["labs"][0]["hidden"], true);
    assert_eq!(preview.status, StatusCode::NOT_FOUND);
    assert_eq!(used.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(shown.status, StatusCode::NO_CONTENT);
    assert_eq!(titles(&back, "labs", "id"), ["DEMO-CPU-01", "DEMO-GPU-02"]);
    Ok(())
}

#[tokio::test]
async fn students_never_receive_the_solution_or_the_hidden_checks() -> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    let batch = Uuid::now_v7();
    upload(&host, &people.admin, &Bundle::sample()?).await?;
    let lab = use_lab(&host, &people.faculty, ("DEMO-CPU-01", 1), "SHAPES").await?;
    host.teach_batch(&people.admin, &people.faculty, batch)
        .await?;
    host.enrol(&people.student, batch);

    let detail = host
        .send(&people.faculty, Method::GET, &format!("/labs/{lab}"), None)
        .await?;
    let (_, faculty_solution) = host
        .raw(
            &people.faculty,
            &format!("/labs/{lab}/versions/1/files/solution.ipynb"),
        )
        .await?;
    let published = host.publish(&people.faculty, (&lab, 1), batch, 0).await?;
    let assignment = published.text("id");
    let page = host
        .send(
            &people.student,
            Method::GET,
            &format!("/assigned/{assignment}"),
            None,
        )
        .await?;
    let listed = host
        .send(&people.student, Method::GET, "/assigned", None)
        .await?;
    let (notebook_status, notebook) = host
        .raw(
            &people.student,
            &format!("/assigned/{assignment}/files/notebook.ipynb"),
        )
        .await?;
    let starter = std::fs::read(fixture().join("DEMO-CPU-01/starter.ipynb"))?;

    assert_eq!(detail.status, StatusCode::OK, "{}", detail.body);
    assert_eq!(
        detail.body["versions"][0]["files"],
        json!(["checks.py", "notebook.ipynb", "solution.ipynb"])
    );
    assert_eq!(detail.body["versions"][0]["manifest"]["rung"], "cpu_only");
    assert!(String::from_utf8_lossy(&faculty_solution).contains(SOLUTION_MARKER));
    assert_eq!(published.status, StatusCode::CREATED, "{}", published.body);
    assert!(
        host.announcements()
            .first()
            .is_some_and(|published| published.checks_key.ends_with("/checks.py"))
    );
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    assert_eq!(page.body["files"], json!(["notebook.ipynb"]));
    assert_eq!(notebook_status, StatusCode::OK);
    assert_eq!(notebook, starter);
    assert!(!leaks(page.body.to_string().as_bytes()));
    assert!(!leaks(listed.body.to_string().as_bytes()));
    for name in ["solution.ipynb", "checks.py"] {
        let (status, bytes) = host
            .raw(
                &people.student,
                &format!("/assigned/{assignment}/files/{name}"),
            )
            .await?;
        assert_eq!(status, StatusCode::NOT_FOUND, "{name}");
        assert!(!leaks(&bytes), "{name}");
    }
    for uri in [
        format!("/labs/{lab}"),
        format!("/labs/{lab}/versions/1/files/solution.ipynb"),
        format!("/labs/{lab}/versions/1/files/checks.py"),
        "/library/labs/DEMO-CPU-01/versions/1".to_owned(),
    ] {
        let (status, bytes) = host.raw(&people.student, &uri).await?;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
        assert!(!leaks(&bytes), "{uri}");
    }
    Ok(())
}

const EDITED_STARTER: &str = r##"{"cells":[{"cell_type":"markdown","metadata":{},"source":["# Sorting tiny shapes\n","\n","Fill in every **TODO** cell."]},{"cell_type":"code","execution_count":null,"metadata":{},"outputs":[],"source":["accuracy = None"]}],"metadata":{},"nbformat":4,"nbformat_minor":5}"##;

async fn manifest_of(
    host: &Host,
    session: &Session,
    version: u32,
) -> Result<Value, Box<dyn Error>> {
    let answer = host
        .send(
            session,
            Method::GET,
            &format!("/library/labs/DEMO-CPU-01/versions/{version}"),
            None,
        )
        .await?;
    Ok(answer.body["manifest"].clone())
}

async fn edit(
    host: &Host,
    session: &Session,
    base_version: u32,
    title: &str,
    files: Value,
) -> Result<Answer, Box<dyn Error>> {
    let mut manifest = manifest_of(host, session, base_version).await?;
    if manifest.is_null() {
        manifest = json!({});
    }
    manifest["title"] = json!(title);
    let mut body = json!({ "base_version": base_version, "manifest": manifest });
    if let (Some(body), Some(files)) = (body.as_object_mut(), files.as_object()) {
        body.extend(files.clone());
    }
    host.send(
        session,
        Method::POST,
        "/library/labs/DEMO-CPU-01/versions",
        Some(body),
    )
    .await
}

fn kinds(history: &Answer) -> Vec<String> {
    history.body["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[tokio::test]
async fn faculty_and_admins_save_a_new_version_and_students_cannot() -> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    upload(&host, &people.admin, &Bundle::sample()?).await?;

    let refused = host
        .send(
            &people.student,
            Method::POST,
            "/library/labs/DEMO-CPU-01/versions",
            Some(json!({ "base_version": 1, "manifest": manifest_of(&host, &people.faculty, 1).await? })),
        )
        .await?;
    let by_faculty = edit(&host, &people.faculty, 1, "Sorting shapes", json!({})).await?;
    let by_admin = edit(&host, &people.admin, 2, "Sorting shapes again", json!({})).await?;
    let first = manifest_of(&host, &people.faculty, 1).await?;
    let third = manifest_of(&host, &people.faculty, 3).await?;

    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(
        by_faculty.status,
        StatusCode::CREATED,
        "{}",
        by_faculty.body
    );
    assert_eq!(by_faculty.body["version"], 2);
    assert_eq!(by_admin.status, StatusCode::CREATED, "{}", by_admin.body);
    assert_eq!(by_admin.body["version"], 3);
    assert_eq!(first["title"], "Sorting tiny shapes");
    assert_eq!(first["version"], 1);
    assert_eq!(third["title"], "Sorting shapes again");
    assert_eq!(third["version"], 3);
    Ok(())
}

#[tokio::test]
async fn an_edit_of_an_old_or_unchanged_version_saves_nothing() -> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    upload(&host, &people.admin, &Bundle::sample()?).await?;
    edit(&host, &people.faculty, 1, "Sorting shapes", json!({})).await?;

    let stale = edit(&host, &people.admin, 1, "Another title", json!({})).await?;
    let unchanged = edit(&host, &people.admin, 2, "Sorting shapes", json!({})).await?;
    let broken = edit(
        &host,
        &people.admin,
        2,
        "Sorting shapes",
        json!({ "checks": "print('no checks here')" }),
    )
    .await?;
    let versions = host
        .send(
            &people.admin,
            Method::GET,
            "/library/labs/DEMO-CPU-01/versions/2",
            None,
        )
        .await?;

    assert_eq!(stale.status, StatusCode::CONFLICT);
    assert_eq!(stale.body["code"], "library_lab_moved");
    assert_eq!(unchanged.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unchanged.body["code"], "library_lab_unchanged");
    assert_eq!(broken.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(broken.body["code"], "library_lab_invalid");
    assert_eq!(versions.body["versions"], json!([1, 2]));
    Ok(())
}

#[tokio::test]
async fn the_history_names_who_changed_what_and_never_shows_solutions_or_checks() -> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    upload(&host, &people.admin, &Bundle::sample()?).await?;
    host.clock.advance(time::Duration::minutes(5));
    let saved = edit(
        &host,
        &people.faculty,
        1,
        "Sorting shapes",
        json!({
            "starter": EDITED_STARTER,
            "solution": EDITED_STARTER.replace("accuracy = None", "accuracy = 0.95 # SAMPLE-SOLUTION-MARKER"),
            "checks": "def check_accuracy(points=10):\n    assert accuracy > 0.9  # SAMPLE-CHECKS-MARKER\n",
        }),
    )
    .await?;
    for hidden in [true, false] {
        host.clock.advance(time::Duration::minutes(5));
        host.send(
            &people.admin,
            Method::PUT,
            "/library/labs/DEMO-CPU-01/hidden",
            Some(json!({ "hidden": hidden })),
        )
        .await?;
    }

    let (student, student_bytes) = host
        .raw(&people.student, "/library/labs/DEMO-CPU-01/history")
        .await?;
    let (_, bytes) = host
        .raw(&people.faculty, "/library/labs/DEMO-CPU-01/history")
        .await?;
    let history = host
        .send(
            &people.faculty,
            Method::GET,
            "/library/labs/DEMO-CPU-01/history",
            None,
        )
        .await?;
    let edit_event = &history.body["events"][2];
    let upload_event = &history.body["events"][3];
    let files: Vec<(String, String)> = edit_event["files"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|file| {
            (
                file["name"].as_str().unwrap_or_default().to_owned(),
                file["change"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    let starter_diff = edit_event["files"][0]["diff"].to_string();

    assert_eq!(saved.status, StatusCode::CREATED, "{}", saved.body);
    assert_eq!(student, StatusCode::FORBIDDEN);
    assert!(!leaks(&student_bytes));
    assert!(!leaks(&bytes));
    assert_eq!(history.body["can_edit"], true);
    assert_eq!(kinds(&history), ["shown", "hidden", "edit", "upload"]);
    assert_eq!(history.body["events"][0]["by"]["name"], "Library Admin");
    assert_eq!(edit_event["version"], 2);
    assert_eq!(edit_event["by"]["name"], "Asha Rao");
    assert_eq!(edit_event["by"]["roles"], json!(["Faculty"]));
    assert_eq!(
        edit_event["changes"],
        json!([{ "field": "Title", "before": "Sorting tiny shapes", "after": "Sorting shapes" }])
    );
    assert_eq!(
        files,
        [
            ("starter.ipynb".to_owned(), "changed".to_owned()),
            ("solution.ipynb".to_owned(), "changed".to_owned()),
            ("checks.py".to_owned(), "changed".to_owned()),
        ]
    );
    assert!(starter_diff.contains(r#"{"kind":"removed","text":"Fill in the **TODO** cells."}"#));
    assert!(starter_diff.contains(r#"{"kind":"added","text":"Fill in every **TODO** cell."}"#));
    assert!(edit_event["files"][1]["diff"].is_null());
    assert!(edit_event["files"][2]["diff"].is_null());
    assert_eq!(upload_event["by"]["name"], "Library Admin");
    assert_eq!(upload_event["file_name"], "sample.zip");
    Ok(())
}

#[tokio::test]
async fn restoring_an_old_version_saves_it_as_the_newest_and_is_recorded() -> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    upload(&host, &people.admin, &Bundle::sample()?).await?;
    edit(
        &host,
        &people.faculty,
        1,
        "Sorting shapes",
        json!({ "starter": EDITED_STARTER }),
    )
    .await?;

    let refused = host
        .send(
            &people.student,
            Method::POST,
            "/library/labs/DEMO-CPU-01/versions/1/restore",
            None,
        )
        .await?;
    let restored = host
        .send(
            &people.faculty,
            Method::POST,
            "/library/labs/DEMO-CPU-01/versions/1/restore",
            None,
        )
        .await?;
    let again = host
        .send(
            &people.admin,
            Method::POST,
            "/library/labs/DEMO-CPU-01/versions/3/restore",
            None,
        )
        .await?;
    let newest = manifest_of(&host, &people.faculty, 3).await?;
    let starter = host
        .send(
            &people.faculty,
            Method::GET,
            "/library/labs/DEMO-CPU-01/versions/3",
            None,
        )
        .await?;
    let history = host
        .send(
            &people.admin,
            Method::GET,
            "/library/labs/DEMO-CPU-01/history",
            None,
        )
        .await?;

    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(restored.status, StatusCode::CREATED, "{}", restored.body);
    assert_eq!(restored.body["version"], 3);
    assert_eq!(again.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(newest["title"], "Sorting tiny shapes");
    assert_eq!(newest["version"], 3);
    assert!(
        starter.body["starter"]
            .to_string()
            .contains("Fill in the **TODO** cells.")
    );
    assert_eq!(kinds(&history), ["restore", "edit", "upload"]);
    assert_eq!(history.body["events"][0]["restored_from"], 1);
    assert_eq!(history.body["events"][0]["by"]["name"], "Asha Rao");
    assert_eq!(
        history.body["events"][0]["changes"],
        json!([{ "field": "Title", "before": "Sorting shapes", "after": "Sorting tiny shapes" }])
    );
    Ok(())
}

async fn trial_of(host: &Host, session: &Session, uri: &str) -> Result<Answer, Box<dyn Error>> {
    host.send(session, Method::POST, uri, None).await
}

async fn trial_folder(host: &Host, trial: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let folder = BlobKey::new(format!("trials/{trial}/files"))?;
    let mut names = Vec::new();
    for key in host.files.list(&folder).await? {
        assert!(!leaks(&host.files.get(&key).await?));
        names.push(
            key.as_str()
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_owned(),
        );
    }
    names.sort();
    Ok(names)
}

async fn count(host: &Host, table: &str) -> Result<i64, Box<dyn Error>> {
    Ok(sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
        .fetch_one(host.pool())
        .await?)
}

#[tokio::test]
async fn faculty_try_a_library_lab_as_students_see_it_and_grade_its_solution_as_a_trial()
-> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    upload(&host, &people.admin, &Bundle::sample()?).await?;

    let started = trial_of(
        &host,
        &people.faculty,
        "/library/labs/DEMO-CPU-01/versions/1/trials",
    )
    .await?;
    assert_eq!(started.status, StatusCode::CREATED, "{}", started.body);
    let trial = started.text("id");
    assert_eq!(started.text("state"), "running");
    assert_eq!(started.text("notebook_path"), format!("/notebooks/{trial}"));
    assert_eq!(trial_folder(&host, &trial).await?, ["notebook.ipynb"]);

    host.run_jobs().await?;
    let graded = host
        .send(
            &people.faculty,
            Method::GET,
            &format!("/library/labs/DEMO-CPU-01/trials/{trial}"),
            None,
        )
        .await?;

    assert_eq!(graded.status, StatusCode::OK, "{}", graded.body);
    assert_eq!(graded.text("state"), "checked");
    assert_eq!(
        graded.body["checks"],
        json!([
            {"name": "model_trains", "points": 4, "passed": true, "message": ""},
            {"name": "accuracy", "points": 6, "passed": false, "message": "accuracy was 0.42, below 0.9"},
        ])
    );
    assert_eq!(graded.body["points_earned"], 4);
    assert_eq!(graded.body["points_possible"], 10);
    assert_eq!(graded.body["output"][0]["text"], "trained\n");
    let runs = host.graded.lock().map_err(|_| "poisoned")?.clone();
    assert_eq!(runs.len(), 1);
    assert!(String::from_utf8_lossy(&runs[0].notebook).contains(SOLUTION_MARKER));
    assert!(String::from_utf8_lossy(&runs[0].checks).contains(CHECKS_MARKER));
    assert_eq!(runs[0].time_limit.seconds(), 120);

    for table in [
        "grading_assignments",
        "grading_submissions",
        "grading_checks",
        "notebooks_versions",
        "labs_assignments",
    ] {
        assert_eq!(count(&host, table).await?, 0, "a trial wrote to {table}");
    }
    let history = host
        .send(
            &people.faculty,
            Method::GET,
            "/library/labs/DEMO-CPU-01/history",
            None,
        )
        .await?;
    let newest = &history.body["events"][0];
    assert_eq!(newest["kind"], "trial");
    assert_eq!(newest["version"], 1);
    assert_eq!(newest["by"]["name"], "Asha Rao");
    Ok(())
}

#[tokio::test]
async fn students_cannot_try_labs_and_no_one_reads_someone_elses_trial() -> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    upload(&host, &people.admin, &Bundle::sample()?).await?;
    let started = trial_of(
        &host,
        &people.admin,
        "/library/labs/DEMO-CPU-01/versions/1/trials",
    )
    .await?;
    let trial = started.text("id");

    let student = trial_of(
        &host,
        &people.student,
        "/library/labs/DEMO-CPU-01/versions/1/trials",
    )
    .await?;
    let peeking = host
        .send(
            &people.student,
            Method::GET,
            &format!("/library/labs/DEMO-CPU-01/trials/{trial}"),
            None,
        )
        .await?;
    let colleague = host
        .send(
            &people.faculty,
            Method::GET,
            &format!("/library/labs/DEMO-CPU-01/trials/{trial}"),
            None,
        )
        .await?;
    let planned = trial_of(
        &host,
        &people.faculty,
        "/library/labs/DEMO-GPU-02/versions/1/trials",
    )
    .await?;

    assert_eq!(student.status, StatusCode::FORBIDDEN);
    assert_eq!(peeking.status, StatusCode::FORBIDDEN);
    assert_eq!(colleague.status, StatusCode::NOT_FOUND);
    assert_eq!(colleague.text("code"), "trial_not_found");
    assert_eq!(planned.status, StatusCode::CONFLICT);
    Ok(())
}

#[tokio::test]
async fn a_lead_tries_a_draft_version_and_the_lab_lists_who_tried_it() -> TestResult {
    let host = Host::start().await?;
    let lead = host.sign_in(Persona::Faculty, "Meera Iyer").await?;
    let other = host.sign_in(Persona::Faculty, "Kiran Das").await?;
    let lab = host.create_lab(&lead, "trial-draft").await?;
    let solution = br#"{"cells": [{"cell_type": "code", "source": "accuracy = 0.97", "metadata": {}, "execution_count": 7, "outputs": [{"output_type": "stream", "name": "stdout", "text": "stale output"}]}], "metadata": {}, "nbformat": 4, "nbformat_minor": 5}"#;
    host.upload(
        &lead,
        &format!("/labs/{lab}/versions/1/files/solution.ipynb"),
        solution,
    )
    .await?;
    host.upload(
        &lead,
        &format!("/labs/{lab}/versions/1/files/checks.py"),
        b"def check_runs(points=2):\n    assert True\n",
    )
    .await?;

    let refused = trial_of(&host, &other, &format!("/labs/{lab}/versions/1/trials")).await?;
    let started = trial_of(&host, &lead, &format!("/labs/{lab}/versions/1/trials")).await?;
    assert_eq!(started.status, StatusCode::CREATED, "{}", started.body);
    let trial = started.text("id");
    assert_eq!(trial_folder(&host, &trial).await?, ["notebook.ipynb"]);
    host.run_jobs().await?;
    let graded = host
        .send(
            &lead,
            Method::GET,
            &format!("/labs/{lab}/versions/1/trials/{trial}"),
            None,
        )
        .await?;
    let detail = host
        .send(&lead, Method::GET, &format!("/labs/{lab}"), None)
        .await?;

    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(graded.text("state"), "checked");
    assert_eq!(graded.body["points_earned"], 2);
    let runs = host.graded.lock().map_err(|_| "poisoned")?.clone();
    assert!(!String::from_utf8_lossy(&runs[0].notebook).contains("stale output"));
    assert_eq!(detail.body["trials"][0]["version"], 1);
    assert_eq!(detail.body["trials"][0]["by"], "Meera Iyer");
    assert_eq!(detail.body["trials"][0]["state"], "checked");
    assert!(detail.body["versions"][0]["published_at"].is_null());
    assert_eq!(count(&host, "grading_submissions").await?, 0);
    Ok(())
}

#[tokio::test]
async fn only_admins_add_a_labs_datasets_and_each_says_how_it_went() -> TestResult {
    let host = Host::start().await?;
    let people = people(&host).await?;
    let mut bundle = Bundle::sample()?;
    bundle.manifest("DEMO-GPU-02", |manifest| {
        manifest["dataset"] = json!({
            "name": "Short reviews",
            "source_url": "https://example.org/short-reviews.zip",
            "licence": "CC BY 4.0",
            "library_slug": "short-reviews"
        });
    })?;
    upload(&host, &people.admin, &bundle).await?;
    host.datasets.refuse_import(
        &DatasetSlug::new("short-reviews")?,
        "https://example.org/short-reviews.zip answered 404 Not Found",
    );
    let path = "/library/labs/DEMO-CPU-01/versions/1/datasets";

    for session in [&people.student, &people.faculty] {
        let refused = host.send(session, Method::POST, path, None).await?;
        assert_eq!(refused.status, StatusCode::FORBIDDEN);
        let everything = host
            .send(session, Method::POST, "/library/datasets", None)
            .await?;
        assert_eq!(everything.status, StatusCode::FORBIDDEN);
    }
    let added = host.send(&people.admin, Method::POST, path, None).await?;
    let everything = host
        .send(&people.admin, Method::POST, "/library/datasets", None)
        .await?;

    assert_eq!(added.status, StatusCode::OK, "{}", added.body);
    let first = &added.body["datasets"][0];
    assert_eq!(first["lab"], "DEMO-CPU-01");
    assert_eq!(first["slug"], "tiny-shapes");
    assert_eq!(first["licence"], "CC0-1.0");
    assert_eq!(first["outcome"], "added");
    assert!(
        first["message"]
            .as_str()
            .is_some_and(|message| message.contains("~/datasets/tiny-shapes/")),
        "{first}"
    );
    let outcomes: Vec<(String, String)> = everything.body["datasets"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|dataset| {
            (
                dataset["slug"].as_str().unwrap_or_default().to_owned(),
                dataset["outcome"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        outcomes,
        [
            ("tiny-shapes".to_owned(), "present".to_owned()),
            ("short-reviews".to_owned(), "failed".to_owned())
        ]
    );
    let failed = everything.body["datasets"][1]["message"]
        .as_str()
        .unwrap_or_default();
    assert!(
        failed.starts_with("Short reviews was not added"),
        "{failed}"
    );
    assert!(failed.contains("404"), "{failed}");
    let audited: Vec<(Option<Uuid>, Option<i16>)> = sqlx::query_as(
        "SELECT actor_id, status FROM audit_events WHERE method = 'POST' AND path = $1 AND status = 200",
    )
    .bind(format!("/api/labs{path}"))
    .fetch_all(host.pool())
    .await?;
    assert_eq!(audited, [(Some(people.admin.id), Some(200))]);
    Ok(())
}

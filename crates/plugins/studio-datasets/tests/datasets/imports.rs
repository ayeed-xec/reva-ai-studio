use std::error::Error;
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use studio_ports::datasets::{
    DatasetImports, DatasetLibrary, DatasetSlug, DeclaredDataset, ImportFailed, Imported,
};
use studio_ports::roster::PersonId;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::support::{OneDrive, TestResult, studio, studio_configured};

const SLUG: &str = "ai4i-2020-maintenance";
const ROWS: &[u8] = b"UDI,Air temperature [K]\n1,298.1\n";

struct Source {
    url: String,
    zips: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

impl Drop for Source {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn zipped() -> Result<Vec<u8>, Box<dyn Error>> {
    let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    writer.add_directory(format!("{SLUG}/"), SimpleFileOptions::default())?;
    writer.start_file(format!("{SLUG}/ai4i2020.csv"), SimpleFileOptions::default())?;
    writer.write_all(ROWS)?;
    writer.start_file("__MACOSX/._ai4i2020.csv", SimpleFileOptions::default())?;
    writer.write_all(b"mac")?;
    Ok(writer.finish()?.into_inner())
}

async fn source() -> Result<Source, Box<dyn Error>> {
    let archive = zipped()?;
    let zips = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route(
            "/files/dataset-ai4i-2020-maintenance-v1.zip",
            get(move |State(zips): State<Arc<AtomicUsize>>| async move {
                zips.fetch_add(1, Ordering::SeqCst);
                ([(header::CONTENT_TYPE, "application/zip")], archive.clone())
            }),
        )
        .route(
            "/files/ai4i2020.csv",
            get(|| async { ([(header::CONTENT_TYPE, "text/csv")], ROWS) }),
        )
        .route(
            "/dataset/601",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    "<html>AI4I</html>",
                )
            }),
        )
        .route(
            "/files/gone.zip",
            get(|| async { StatusCode::NOT_FOUND.into_response() }),
        )
        .with_state(zips.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", listener.local_addr()?);
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok(Source { url, zips, task })
}

fn declared(source_url: String) -> Result<DeclaredDataset, Box<dyn Error>> {
    Ok(DeclaredDataset {
        slug: DatasetSlug::new(SLUG)?,
        name: "AI4I 2020 maintenance".to_owned(),
        source_url,
        licence: "CC BY 4.0".to_owned(),
        lab: "C01".to_owned(),
    })
}

#[tokio::test]
async fn a_declared_dataset_is_added_as_shared_reva_keeping_the_file_names_the_lab_reads()
-> TestResult {
    let source = source().await?;
    let studio = studio().await?;
    let admin = studio.admin().await?;
    let student = studio.student().await?;

    let imported = studio
        .intake
        .import(
            PersonId::from_uuid(admin.id),
            &declared(format!(
                "{}/files/dataset-ai4i-2020-maintenance-v1.zip",
                source.url
            ))?,
        )
        .await?;

    assert_eq!(
        imported,
        Imported::Added {
            files: 1,
            bytes: u64::try_from(ROWS.len())?
        }
    );
    let seen = studio
        .library
        .visible(PersonId::from_uuid(student.id), &[DatasetSlug::new(SLUG)?])
        .await?;
    assert_eq!(seen.len(), 1);
    let files = studio.library.files(&seen[0]).await?;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "ai4i2020.csv");
    assert_eq!(
        studio
            .library
            .read(&seen[0], "ai4i2020.csv", 1_000)
            .await?
            .as_deref(),
        Some(ROWS)
    );
    let (kind, licence, origin): (String, Option<String>, String) = sqlx::query_as(
        "SELECT e.kind, e.licence, v.origin FROM datasets_entries e \
         JOIN datasets_versions v ON v.dataset_id = e.id WHERE e.slug = $1",
    )
    .bind(SLUG)
    .fetch_one(studio.pool())
    .await?;
    assert_eq!(
        (kind.as_str(), licence.as_deref(), origin.as_str()),
        ("reva", Some("CC BY 4.0"), "library")
    );
    let audit: Vec<(String, String)> = sqlx::query_as(
        "SELECT a.action, a.reason FROM datasets_audit a \
         JOIN datasets_entries e ON e.id = a.dataset_id WHERE e.slug = $1",
    )
    .bind(SLUG)
    .fetch_all(studio.pool())
    .await?;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].0, "imported");
    assert!(audit[0].1.contains("C01"), "{}", audit[0].1);
    Ok(())
}

#[tokio::test]
async fn a_dataset_already_in_the_library_is_left_alone() -> TestResult {
    let source = source().await?;
    let studio = studio().await?;
    let admin = studio.admin().await?;
    let address = format!("{}/files/dataset-ai4i-2020-maintenance-v1.zip", source.url);
    studio
        .intake
        .import(PersonId::from_uuid(admin.id), &declared(address.clone())?)
        .await?;

    let again = studio
        .intake
        .import(PersonId::from_uuid(admin.id), &declared(address)?)
        .await?;

    assert_eq!(again, Imported::AlreadyPresent);
    assert_eq!(source.zips.load(Ordering::SeqCst), 1);
    let entries: i64 = sqlx::query_scalar("SELECT count(*) FROM datasets_entries WHERE slug = $1")
        .bind(SLUG)
        .fetch_one(studio.pool())
        .await?;
    assert_eq!(entries, 1);
    Ok(())
}

#[tokio::test]
async fn a_failed_download_says_why_and_adds_nothing() -> TestResult {
    let source = source().await?;
    let studio = studio().await?;
    let admin = studio.admin().await?;
    let by = PersonId::from_uuid(admin.id);

    let missing = studio
        .intake
        .import(by, &declared(format!("{}/files/gone.zip", source.url))?)
        .await;
    let page = studio
        .intake
        .import(by, &declared(format!("{}/dataset/601", source.url))?)
        .await;
    let unreachable = studio
        .intake
        .import(by, &declared("http://127.0.0.1:9/files/x.zip".to_owned())?)
        .await;

    let Err(ImportFailed(missing)) = missing else {
        return Err("a missing file was imported".into());
    };
    assert!(missing.contains("404"), "{missing}");
    let Err(ImportFailed(page)) = page else {
        return Err("a web page was imported".into());
    };
    assert!(page.contains("web page"), "{page}");
    assert!(page.contains("library_source"), "{page}");
    let Err(ImportFailed(unreachable)) = unreachable else {
        return Err("an unreachable address was imported".into());
    };
    assert!(
        unreachable.contains("could not be reached"),
        "{unreachable}"
    );
    let entries: i64 = sqlx::query_scalar("SELECT count(*) FROM datasets_entries")
        .fetch_one(studio.pool())
        .await?;
    assert_eq!(entries, 0);
    let staged: i64 = sqlx::query_scalar("SELECT count(*) FROM datasets_uploads")
        .fetch_one(studio.pool())
        .await?;
    assert_eq!(staged, 0);
    Ok(())
}

#[tokio::test]
async fn the_library_source_setting_says_where_the_dataset_files_are_kept() -> TestResult {
    let source = source().await?;
    let studio = studio_configured(
        OneDrive::Off,
        &format!(
            "library_source = \"{}/files/dataset-{{slug}}-v1.zip\"\n",
            source.url
        ),
    )
    .await?;
    let admin = studio.admin().await?;

    let imported = studio
        .intake
        .import(
            PersonId::from_uuid(admin.id),
            &declared(format!("{}/dataset/601", source.url))?,
        )
        .await?;

    assert!(
        matches!(imported, Imported::Added { files: 1, .. }),
        "{imported:?}"
    );
    let source_text: String =
        sqlx::query_scalar("SELECT source FROM datasets_entries WHERE slug = $1")
            .bind(SLUG)
            .fetch_one(studio.pool())
            .await?;
    assert!(source_text.ends_with("/dataset/601"), "{source_text}");
    Ok(())
}

#[tokio::test]
async fn a_single_file_keeps_the_name_in_its_address() -> TestResult {
    let source = source().await?;
    let studio = studio().await?;
    let admin = studio.admin().await?;

    studio
        .intake
        .import(
            PersonId::from_uuid(admin.id),
            &declared(format!("{}/files/ai4i2020.csv", source.url))?,
        )
        .await?;

    let seen = studio
        .library
        .visible(PersonId::from_uuid(admin.id), &[DatasetSlug::new(SLUG)?])
        .await?;
    let files = studio.library.files(&seen[0]).await?;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "ai4i2020.csv");
    Ok(())
}

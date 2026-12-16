use std::io::Cursor;
use std::num::NonZeroU32;

use axum::http::StatusCode;
use calamine::{Data, Reader, Xlsx};
use serde_json::json;
use studio_db::jobs::{JobId, NewJob};
use time::{Date, Month};
use uuid::Uuid;

use crate::support::{Studio, TestResult, admin, mentor, studio};

const WEEK: &str = "2026-11-30";
const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

fn tuesday() -> Result<Date, time::error::ComponentRange> {
    Date::from_calendar_date(2026, Month::December, 1)
}

struct Classes {
    a: Uuid,
    b: Uuid,
    mentor_a: Uuid,
}

async fn classes(studio: &Studio) -> Result<Classes, Box<dyn std::error::Error>> {
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let mentor_a = studio
        .person("Fixture Mentor", "faculty", (a, "Batch A"), "faculty")
        .await?;
    let first = studio
        .person("Fixture Student One", "student", (a, "Batch A"), "student")
        .await?;
    let second = studio
        .person("Fixture Student Two", "student", (b, "Batch B"), "student")
        .await?;
    studio.activity(first, tuesday()?, 2, 1.5).await?;
    studio.activity(second, tuesday()?, 1, 0.5).await?;
    Ok(Classes { a, b, mentor_a })
}

fn names(workbook: &[u8], sheet: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(workbook.to_vec()))?;
    let range = book.worksheet_range(sheet)?;
    Ok(range
        .rows()
        .skip(1)
        .filter_map(|row| match row.first() {
            Some(Data::String(name)) => Some(name.clone()),
            _ => None,
        })
        .collect())
}

#[tokio::test]
async fn an_admin_downloads_the_whole_studio_as_a_workbook_with_every_sheet() -> TestResult {
    let studio = studio().await?;
    classes(&studio).await?;

    let reply = studio
        .get(
            &admin(),
            &format!("/api/insights/weekly-report?format=xlsx&week={WEEK}"),
        )
        .await?;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.content_type, XLSX);
    let book: Xlsx<_> = Xlsx::new(Cursor::new(reply.bytes.clone()))?;
    assert_eq!(
        book.sheet_names(),
        vec!["Summary", "Attendance", "Labs", "Grades", "GPU", "AI usage"]
    );
    let mut book = book;
    let gpu = book.worksheet_range("GPU")?;
    let minutes: Vec<f64> = gpu
        .rows()
        .skip(1)
        .filter_map(|row| match row.get(2) {
            Some(Data::Float(value)) => Some(*value),
            _ => None,
        })
        .collect();
    assert!(
        (minutes.iter().sum::<f64>() - 120.0).abs() < 1e-9,
        "{minutes:?}"
    );
    assert_eq!(names(&reply.bytes, "Labs")?.len(), 3);
    Ok(())
}

#[tokio::test]
async fn the_pdf_is_a_valid_document() -> TestResult {
    let studio = studio().await?;
    classes(&studio).await?;

    let reply = studio
        .get(
            &admin(),
            &format!("/api/insights/weekly-report?format=pdf&week={WEEK}"),
        )
        .await?;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.content_type, "application/pdf");
    let document = lopdf::Document::load_mem(&reply.bytes)?;
    assert!(!document.get_pages().is_empty());
    Ok(())
}

#[tokio::test]
async fn a_mentor_sees_only_their_own_batch() -> TestResult {
    let studio = studio().await?;
    let classes = classes(&studio).await?;
    let caller = mentor(classes.mentor_a);

    let own = studio
        .get(
            &caller,
            &format!("/api/insights/weekly-report?format=xlsx&week={WEEK}"),
        )
        .await?;
    let other = studio
        .get(
            &caller,
            &format!(
                "/api/insights/weekly-report?format=pdf&week={WEEK}&batch={}",
                classes.b
            ),
        )
        .await?;
    let chosen = studio
        .get(
            &caller,
            &format!(
                "/api/insights/weekly-report?format=xlsx&week={WEEK}&batch={}",
                classes.a
            ),
        )
        .await?;

    assert_eq!(own.status, StatusCode::OK);
    assert_eq!(
        names(&own.bytes, "Attendance")?,
        vec!["Fixture Student One"]
    );
    assert_eq!(other.status, StatusCode::FORBIDDEN);
    assert_eq!(chosen.status, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn someone_who_mentors_no_batch_gets_no_report() -> TestResult {
    let studio = studio().await?;
    classes(&studio).await?;

    let reply = studio
        .get(
            &mentor(Uuid::now_v7()),
            "/api/insights/weekly-report?format=xlsx",
        )
        .await?;

    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn the_weekly_job_mails_both_files_to_subscribers() -> TestResult {
    let studio = studio().await?;
    let classes = classes(&studio).await?;
    sqlx::query(
        "INSERT INTO insights_report_subscribers (user_id, whole_studio, named, subscribed_at)
         VALUES ($1, false, true, now())",
    )
    .bind(classes.mentor_a)
    .execute(studio.pool())
    .await?;

    studio_db::store::enqueue_job(
        studio.pool(),
        &NewJob {
            id: JobId::generate(),
            kind: "insights.mail_weekly_reports",
            idempotency_key: WEEK,
            payload: &json!({ "week": WEEK }),
            max_attempts: NonZeroU32::MIN,
            run_at: studio.state.clock.now(),
        },
    )
    .await?;
    studio.settle().await?;

    let mailed = studio
        .mailed
        .lock()
        .map_err(|error| error.to_string())?
        .clone();
    assert_eq!(mailed.len(), 1);
    let request = &mailed[0].request;
    let files = &mailed[0].files;
    assert_eq!(request.recipient.as_uuid(), classes.mentor_a);
    assert_eq!(request.topic, "insights.weekly_report");
    assert_eq!(request.facts["week"], WEEK);
    let file_names: Vec<&str> = files.iter().map(|file| file.file_name.as_str()).collect();
    assert_eq!(
        file_names,
        vec![
            "weekly-report-2026-11-30.xlsx",
            "weekly-report-2026-11-30.pdf"
        ]
    );
    assert_eq!(
        names(&files[0].bytes, "Grades")?,
        vec!["Fixture Student One"]
    );
    lopdf::Document::load_mem(&files[1].bytes)?;
    Ok(())
}

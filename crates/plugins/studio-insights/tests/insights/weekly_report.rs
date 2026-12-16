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
        vec![
            "Summary",
            "Attendance",
            "Labs",
            "Grades",
            "GPU",
            "AI usage",
            "Lab attendance",
            "Attendance by student"
        ]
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
    studio.grant(classes.mentor_a, "faculty").await?;
    subscribe(&studio, classes.mentor_a).await?;

    let mailed = run_weekly_mail(&studio).await?;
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

#[tokio::test]
async fn a_mentor_whose_batch_was_revoked_is_not_mailed_its_report() -> TestResult {
    let studio = studio().await?;
    let classes = classes(&studio).await?;
    studio.grant(classes.mentor_a, "faculty").await?;
    subscribe(&studio, classes.mentor_a).await?;
    studio.records.revoke(classes.mentor_a);

    let mailed = run_weekly_mail(&studio).await?;
    assert_eq!(mailed.len(), 0);
    Ok(())
}

async fn subscribe(studio: &Studio, user: Uuid) -> TestResult {
    sqlx::query(
        "INSERT INTO insights_report_subscribers (user_id, subscribed_at) VALUES ($1, now())",
    )
    .bind(user)
    .execute(studio.pool())
    .await?;
    Ok(())
}

async fn run_weekly_mail(
    studio: &Studio,
) -> Result<Vec<studio_plugin::events::NotificationWithFiles>, Box<dyn std::error::Error>> {
    studio_db::store::enqueue_job(
        studio.pool(),
        &NewJob {
            id: JobId::generate(),
            kind: "insights.mail_weekly_reports",
            idempotency_key: &Uuid::now_v7().to_string(),
            payload: &json!({ "week": WEEK }),
            max_attempts: NonZeroU32::MIN,
            run_at: studio.state.clock.now(),
        },
    )
    .await?;
    studio.settle().await?;
    Ok(studio
        .mailed
        .lock()
        .map_err(|error| error.to_string())?
        .clone())
}

async fn subscribed(studio: &Studio, user: Uuid) -> Result<bool, Box<dyn std::error::Error>> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM insights_report_subscribers WHERE user_id = $1)",
    )
    .bind(user)
    .fetch_one(studio.pool())
    .await?)
}

#[tokio::test]
async fn an_admin_gets_the_whole_studio_with_names() -> TestResult {
    let studio = studio().await?;
    classes(&studio).await?;
    let admin = studio.user("Fixture Admin").await?;
    studio.grant(admin, "admin").await?;
    subscribe(&studio, admin).await?;

    let mailed = run_weekly_mail(&studio).await?;

    assert_eq!(mailed.len(), 1);
    assert_eq!(mailed[0].request.facts["scope"], "the whole studio");
    assert_eq!(
        names(&mailed[0].files[0].bytes, "Labs")?,
        vec![
            "Fixture Mentor",
            "Fixture Student One",
            "Fixture Student Two"
        ]
    );
    Ok(())
}

#[tokio::test]
async fn a_demoted_admin_no_longer_gets_the_whole_studio() -> TestResult {
    let studio = studio().await?;
    let classes = classes(&studio).await?;
    studio.grant(classes.mentor_a, "admin").await?;
    studio.grant(classes.mentor_a, "faculty").await?;
    subscribe(&studio, classes.mentor_a).await?;
    studio.revoke(classes.mentor_a, "admin").await?;

    let mailed = run_weekly_mail(&studio).await?;

    assert_eq!(mailed.len(), 1);
    assert_eq!(mailed[0].request.facts["scope"], "your batches");
    assert_eq!(
        names(&mailed[0].files[0].bytes, "Labs")?,
        vec!["Fixture Student One"]
    );
    Ok(())
}

#[tokio::test]
async fn a_reader_without_names_gets_pseudonyms() -> TestResult {
    let studio = studio().await?;
    classes(&studio).await?;
    let reader = studio.user("Fixture Manager").await?;
    studio.grant(reader, "management").await?;
    subscribe(&studio, reader).await?;

    let mailed = run_weekly_mail(&studio).await?;

    assert_eq!(mailed.len(), 1);
    let shown = names(&mailed[0].files[0].bytes, "Labs")?;
    assert_eq!(shown.len(), 3);
    assert!(shown.iter().all(|name| name.starts_with("P-")), "{shown:?}");
    Ok(())
}

#[tokio::test]
async fn a_disabled_or_unentitled_subscriber_gets_nothing_and_is_dropped() -> TestResult {
    let studio = studio().await?;
    let classes = classes(&studio).await?;
    let admin = studio.user("Fixture Admin").await?;
    studio.grant(admin, "admin").await?;
    subscribe(&studio, admin).await?;
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(admin)
        .execute(studio.pool())
        .await?;
    subscribe(&studio, classes.mentor_a).await?;

    let mailed = run_weekly_mail(&studio).await?;

    assert_eq!(mailed, Vec::new());
    assert!(!subscribed(&studio, admin).await?);
    assert!(!subscribed(&studio, classes.mentor_a).await?);
    Ok(())
}

#[tokio::test]
async fn a_mentor_sees_only_their_own_batch_in_the_batch_column() -> TestResult {
    let studio = studio().await?;
    let classes = classes(&studio).await?;
    let both = studio
        .person(
            "Fixture Student Both",
            "student",
            (classes.a, "Batch A"),
            "student",
        )
        .await?;
    sqlx::query(
        "INSERT INTO insights_memberships (user_id, cohort_id, cohort, relation) VALUES ($1, $2, 'Batch B', 'student')",
    )
    .bind(both)
    .bind(classes.b)
    .execute(studio.pool())
    .await?;
    sqlx::query("UPDATE insights_people SET cohorts = 'Batch A, Batch B' WHERE user_id = $1")
        .bind(both)
        .execute(studio.pool())
        .await?;

    let reply = studio
        .get(
            &mentor(classes.mentor_a),
            &format!("/api/insights/weekly-report?format=xlsx&week={WEEK}"),
        )
        .await?;

    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(reply.bytes))?;
    let range = book.worksheet_range("Attendance")?;
    let batches: Vec<String> = range
        .rows()
        .skip(1)
        .filter_map(|row| match row.get(1) {
            Some(Data::String(batch)) => Some(batch.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(batches, vec!["Batch A", "Batch A"]);
    Ok(())
}

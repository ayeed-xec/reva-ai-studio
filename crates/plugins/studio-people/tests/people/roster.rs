use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona::Admin;
use time::{Duration, OffsetDateTime};

use crate::support::{Host, TestResult, roster};

const CLASS: [(&str, &str, &str); 3] = [
    ("R23CS0101", "Diya Patel", "diya.patel@example.edu"),
    ("R23CS0102", "Sneha Kulkarni", "sneha.kulkarni@example.edu"),
    ("R23CS0103", "Arjun Gowda", "arjun.gowda@example.edu"),
];

fn counts(report: &Value) -> (u64, u64, u64, u64) {
    let count = |field: &str| report[field].as_u64().unwrap_or(u64::MAX);
    (
        count("rows"),
        count("added"),
        count("updated"),
        count("unchanged"),
    )
}

async fn last_change(host: &Host) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    sqlx::query_scalar("SELECT max(updated_at) FROM people_enrolments")
        .fetch_one(host.pool())
        .await
}

#[tokio::test]
async fn importing_the_same_roster_twice_changes_nothing() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;
    let import = format!("/api/people/cohorts/{batch}/roster");
    let view = format!("/api/people/cohorts/{batch}");

    let first = host
        .send(Some(&admin), Method::POST, &import, Some(&roster(&CLASS)))
        .await?;
    let roster_after_first = host
        .send(Some(&admin), Method::GET, &view, None)
        .await?
        .json()?;
    let changed_after_first = last_change(&host).await?;
    host.clock.advance(Duration::hours(1));
    let second = host
        .send(Some(&admin), Method::POST, &import, Some(&roster(&CLASS)))
        .await?;

    assert_eq!(first.status, StatusCode::OK, "{}", first.text);
    assert_eq!(counts(&first.json()?), (3, 3, 0, 0));
    assert_eq!(second.status, StatusCode::OK, "{}", second.text);
    assert_eq!(counts(&second.json()?), (3, 0, 0, 3));
    assert_eq!(
        host.send(Some(&admin), Method::GET, &view, None)
            .await?
            .json()?,
        roster_after_first
    );
    assert_eq!(last_change(&host).await?, changed_after_first);
    Ok(())
}

#[tokio::test]
async fn an_imported_roster_lists_the_students_by_roll_number() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;
    host.send(
        Some(&admin),
        Method::POST,
        &format!("/api/people/cohorts/{batch}/roster"),
        Some(&roster(&[CLASS[2], CLASS[0]])),
    )
    .await?;

    let view = host
        .send(
            Some(&admin),
            Method::GET,
            &format!("/api/people/cohorts/{batch}"),
            None,
        )
        .await?
        .json()?;

    assert_eq!(view["cohort"]["enrolled"], 2);
    assert_eq!(
        view["enrolments"],
        json!([
            { "roll_number": "R23CS0101", "display_name": "Diya Patel", "email": "diya.patel@example.edu" },
            { "roll_number": "R23CS0103", "display_name": "Arjun Gowda", "email": "arjun.gowda@example.edu" },
        ])
    );
    Ok(())
}

#[tokio::test]
async fn a_corrected_row_updates_only_that_student() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;
    let import = format!("/api/people/cohorts/{batch}/roster");
    host.send(Some(&admin), Method::POST, &import, Some(&roster(&CLASS)))
        .await?;

    let corrected = host
        .send(
            Some(&admin),
            Method::POST,
            &import,
            Some(&roster(&[
                CLASS[0],
                (
                    "R23CS0102",
                    "Sneha R Kulkarni",
                    "sneha.kulkarni@example.edu",
                ),
            ])),
        )
        .await?
        .json()?;

    assert_eq!(counts(&corrected), (2, 0, 1, 1));
    assert_eq!(corrected["not_in_file"], 1);
    Ok(())
}

#[tokio::test]
async fn the_dry_run_reports_row_errors_and_saves_nothing() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;

    let preview = host
        .send(
            Some(&admin),
            Method::POST,
            &format!("/api/people/cohorts/{batch}/roster/preview"),
            Some(&roster(&[
                CLASS[0],
                ("R23CS0102", "Sneha Kulkarni", "not-an-address"),
                CLASS[2],
            ])),
        )
        .await?;
    let view = host
        .send(
            Some(&admin),
            Method::GET,
            &format!("/api/people/cohorts/{batch}"),
            None,
        )
        .await?
        .json()?;

    assert_eq!(preview.status, StatusCode::OK);
    let report = preview.json()?;
    assert_eq!(counts(&report), (3, 2, 0, 0));
    assert_eq!(
        report["errors"],
        json!([{
            "line": 3,
            "roll_number": "R23CS0102",
            "message": "not-an-address is not an email address.",
        }])
    );
    assert_eq!(view["enrolments"], json!([]));
    Ok(())
}

#[tokio::test]
async fn an_import_with_any_bad_row_is_refused_whole() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;

    let answer = host
        .send(
            Some(&admin),
            Method::POST,
            &format!("/api/people/cohorts/{batch}/roster"),
            Some(&roster(&[CLASS[0], ("", "No Roll", "no.roll@example.edu")])),
        )
        .await?;
    let view = host
        .send(
            Some(&admin),
            Method::GET,
            &format!("/api/people/cohorts/{batch}"),
            None,
        )
        .await?
        .json()?;

    assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(answer.json()?["code"], "roster_has_errors");
    assert_eq!(view["enrolments"], json!([]));
    Ok(())
}

#[tokio::test]
async fn a_file_without_the_named_columns_is_refused_with_the_missing_column() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;

    let answer = host
        .send(
            Some(&admin),
            Method::POST,
            &format!("/api/people/cohorts/{batch}/roster/preview"),
            Some(&json!({ "csv": "usn,student,mail\nR1,A,a@example.edu\n" })),
        )
        .await?;

    assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        answer.json()?["message"],
        "The header row has no roll_number column. The first row must name the columns roll_number, name and email."
    );
    Ok(())
}

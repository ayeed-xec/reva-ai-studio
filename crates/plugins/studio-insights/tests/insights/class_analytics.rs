use std::io::Cursor;

use axum::http::StatusCode;
use calamine::{Data, Reader, Xlsx};
use serde_json::Value;
use studio_plugin::{Caller, UserId};
use studio_ports::class_records::{LabSession, Mark, StudentMark, StudentWork};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use studio_insights::{VIEW, WEEKLY_REPORT};

use crate::support::{Studio, TestResult, admin, mentor, studio};

const WEEK: &str = "2026-11-30";

struct Seeded {
    a: Uuid,
    b: Uuid,
    mentor_a: Uuid,
    lab: Uuid,
    steady: Uuid,
    missing: Uuid,
}

fn mark(user: Uuid, name: &str, mark: Mark, corrected: bool) -> StudentMark {
    StudentMark {
        user_id: user,
        name: name.to_owned(),
        roll_number: Some(format!("R-{}", &name[name.len() - 1..])),
        mark,
        corrected,
        gpu_minutes: 15,
    }
}

fn session(
    batch: Uuid,
    batch_name: &str,
    lab: Uuid,
    starts_at: OffsetDateTime,
    students: Vec<StudentMark>,
) -> LabSession {
    LabSession {
        reservation_id: Uuid::now_v7(),
        batch_id: batch,
        batch_name: batch_name.to_owned(),
        lab_id: Some(lab),
        title: "Generated lab".to_owned(),
        starts_at,
        ends_at: starts_at + Duration::hours(2),
        planned_gpu_minutes: 40,
        finalised: true,
        students,
    }
}

async fn seeded(studio: &Studio) -> Result<Seeded, Box<dyn std::error::Error>> {
    let (a, b, lab) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let mentor_a = studio
        .person("Fixture Mentor", "faculty", (a, "Batch A"), "faculty")
        .await?;
    studio.records.batch(a, "Batch A", &[mentor_a]);
    studio.records.batch(b, "Batch B", &[]);
    let (steady, missing, other) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let first = OffsetDateTime::from_unix_timestamp(1_795_494_600)?;
    let second = OffsetDateTime::from_unix_timestamp(1_796_099_400)?;
    studio.records.hold(session(
        a,
        "Batch A",
        lab,
        first,
        vec![
            mark(steady, "Generated Student 1", Mark::Completed, false),
            mark(missing, "Generated Student 2", Mark::Absent, false),
        ],
    ));
    studio.records.hold(session(
        a,
        "Batch A",
        lab,
        second,
        vec![
            mark(steady, "Generated Student 1", Mark::Present, true),
            mark(missing, "Generated Student 2", Mark::Absent, false),
        ],
    ));
    studio.records.hold(session(
        b,
        "Batch B",
        lab,
        second,
        vec![mark(other, "Generated Student 9", Mark::Joined, false)],
    ));
    studio.records.did(StudentWork {
        user_id: steady,
        lab_id: lab,
        points_earned: 9,
        points_possible: 10,
        failed_checks: 0,
        ai_written_cells: 2,
        total_cells: 10,
    });
    Ok(Seeded {
        a,
        b,
        mentor_a,
        lab,
        steady,
        missing,
    })
}

fn json(bytes: &[u8]) -> Result<Value, serde_json::Error> {
    serde_json::from_slice(bytes)
}

#[tokio::test]
async fn a_mentor_sees_figures_for_their_own_batch_only() -> TestResult {
    let studio = studio().await?;
    let seeded = seeded(&studio).await?;
    let caller = mentor(seeded.mentor_a);

    let own = studio.get(&caller, "/api/insights/class-analytics").await?;
    assert_eq!(own.status, StatusCode::OK);
    let body = json(&own.bytes)?;
    assert_eq!(body["totals"]["sessions"], 2);
    assert_eq!(body["totals"]["attendance_rate"], 0.5);
    assert_eq!(body["totals"]["completion_rate"], 0.25);
    assert_eq!(body["totals"]["average_mark_percent"], 90.0);
    assert_eq!(body["totals"]["ai_written_percent"], 20.0);
    assert_eq!(body["totals"]["gpu_minutes_planned"], 80);
    assert_eq!(body["totals"]["gpu_minutes_used"], 60);
    assert_eq!(body["at_risk"], 1);
    let students = body["students"].as_array().ok_or("students")?;
    assert_eq!(students.len(), 2);
    assert_eq!(students[0]["user_id"], seeded.missing.to_string());
    assert_eq!(students[0]["at_risk"], true);
    assert_eq!(students[1]["user_id"], seeded.steady.to_string());
    assert_eq!(students[1]["corrected"], 1);
    assert_eq!(body["labs"][0]["id"], seeded.lab.to_string());
    assert_eq!(body["trend"].as_array().map(Vec::len), Some(2));
    assert!(!String::from_utf8_lossy(&own.bytes).contains("Generated Student 9"));

    let other = studio
        .get(
            &caller,
            &format!("/api/insights/class-analytics?batch={}", seeded.b),
        )
        .await?;
    assert_eq!(other.status, StatusCode::FORBIDDEN);
    let chosen = studio
        .get(
            &caller,
            &format!("/api/insights/class-analytics?batch={}", seeded.a),
        )
        .await?;
    assert_eq!(chosen.status, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn a_mentor_without_a_batch_sees_nothing() -> TestResult {
    let studio = studio().await?;
    seeded(&studio).await?;
    let lonely = studio
        .get(&mentor(Uuid::now_v7()), "/api/insights/class-analytics")
        .await?;
    assert_eq!(lonely.status, StatusCode::OK);
    let body = json(&lonely.bytes)?;
    assert_eq!(body["totals"]["sessions"], 0);
    assert_eq!(body["choices"].as_array().map(Vec::len), Some(0));
    Ok(())
}

#[tokio::test]
async fn an_admin_sees_every_batch_and_a_student_is_refused() -> TestResult {
    let studio = studio().await?;
    seeded(&studio).await?;

    let all = studio
        .get(&admin(), "/api/insights/class-analytics")
        .await?;
    assert_eq!(all.status, StatusCode::OK);
    let body = json(&all.bytes)?;
    assert_eq!(body["totals"]["sessions"], 3);
    assert_eq!(body["batches"].as_array().map(Vec::len), Some(2));

    let student = Caller::new(UserId::from_uuid(Uuid::now_v7()), []);
    let refused = studio
        .get(&student, "/api/insights/class-analytics")
        .await?;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    Ok(())
}

fn rows(workbook: &[u8], sheet: &str) -> Result<Vec<Vec<String>>, Box<dyn std::error::Error>> {
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(workbook.to_vec()))?;
    let range = book.worksheet_range(sheet)?;
    Ok(range
        .rows()
        .map(|row| {
            row.iter()
                .map(|cell| match cell {
                    Data::String(text) => text.clone(),
                    Data::Float(value) => format!("{value}"),
                    Data::Int(value) => format!("{value}"),
                    _ => String::new(),
                })
                .collect()
        })
        .collect())
}

#[tokio::test]
async fn the_weekly_report_carries_lab_attendance_for_the_mentors_batch() -> TestResult {
    let studio = studio().await?;
    let seeded = seeded(&studio).await?;

    let reply = studio
        .get(
            &mentor(seeded.mentor_a),
            &format!("/api/insights/weekly-report?format=xlsx&week={WEEK}"),
        )
        .await?;
    assert_eq!(reply.status, StatusCode::OK);
    let batches = rows(&reply.bytes, "Lab attendance")?;
    assert_eq!(batches.len(), 2, "{batches:?}");
    assert_eq!(batches[1][0], "Batch A");
    assert_eq!(batches[1][1], "1");
    assert_eq!(batches[1][4], "1");
    assert_eq!(batches[1][6], "1");
    assert_eq!(batches[1][7], "50");
    let students = rows(&reply.bytes, "Attendance by student")?;
    let names: Vec<&str> = students.iter().skip(1).map(|row| row[0].as_str()).collect();
    assert_eq!(names, ["Generated Student 1", "Generated Student 2"]);

    let pdf = studio
        .get(
            &mentor(seeded.mentor_a),
            &format!("/api/insights/weekly-report?format=pdf&week={WEEK}"),
        )
        .await?;
    assert_eq!(pdf.status, StatusCode::OK);
    let document = lopdf::Document::load_mem(&pdf.bytes)?;
    let pages: Vec<u32> = document.get_pages().keys().copied().collect();
    let text = document.extract_text(&pages)?;
    assert!(text.contains("Lab attendance"), "{text}");
    assert!(!text.contains("Batch B"));
    Ok(())
}

#[tokio::test]
async fn management_without_people_rights_gets_figures_but_no_names() -> TestResult {
    let studio = studio().await?;
    seeded(&studio).await?;
    let management = Caller::new(UserId::from_uuid(Uuid::now_v7()), [VIEW, WEEKLY_REPORT]);
    let reply = studio
        .get(&management, "/api/insights/class-analytics")
        .await?;
    assert_eq!(reply.status, StatusCode::OK);
    let body = json(&reply.bytes)?;
    assert_eq!(body["totals"]["sessions"], 3);
    assert_eq!(body["students"].as_array().map(Vec::len), Some(0));
    assert!(!String::from_utf8_lossy(&reply.bytes).contains("Generated Student"));
    Ok(())
}

#[tokio::test]
async fn a_revoked_mentor_loses_the_batch_at_once() -> TestResult {
    let studio = studio().await?;
    let seeded = seeded(&studio).await?;
    let caller = mentor(seeded.mentor_a);
    let before = studio
        .get(
            &caller,
            &format!("/api/insights/weekly-report?format=xlsx&week={WEEK}"),
        )
        .await?;
    assert_eq!(before.status, StatusCode::OK);
    studio.records.revoke(seeded.mentor_a);
    let after = studio
        .get(
            &caller,
            &format!("/api/insights/weekly-report?format=xlsx&week={WEEK}"),
        )
        .await?;
    assert_eq!(after.status, StatusCode::FORBIDDEN);
    let chosen = studio
        .get(
            &caller,
            &format!(
                "/api/insights/weekly-report?format=pdf&week={WEEK}&batch={}",
                seeded.a
            ),
        )
        .await?;
    assert_eq!(chosen.status, StatusCode::FORBIDDEN);
    let analytics = studio.get(&caller, "/api/insights/class-analytics").await?;
    assert_eq!(
        json(&analytics.bytes)?["students"].as_array().map(Vec::len),
        Some(0)
    );
    Ok(())
}

#[tokio::test]
async fn a_studio_reader_who_mentors_a_batch_gets_names_only_for_that_batch() -> TestResult {
    let studio = studio().await?;
    let seeded = seeded(&studio).await?;
    let reader = Caller::new(UserId::from_uuid(seeded.mentor_a), [VIEW, WEEKLY_REPORT]);

    let reply = studio
        .get(
            &reader,
            &format!("/api/insights/weekly-report?format=xlsx&week={WEEK}"),
        )
        .await?;
    assert_eq!(reply.status, StatusCode::OK);
    let batches = rows(&reply.bytes, "Lab attendance")?;
    assert_eq!(batches.len(), 3, "{batches:?}");
    let students = rows(&reply.bytes, "Attendance by student")?;
    let names: Vec<&str> = students.iter().skip(1).map(|row| row[0].as_str()).collect();
    assert_eq!(names, ["Generated Student 1", "Generated Student 2"]);

    let analytics = studio.get(&reader, "/api/insights/class-analytics").await?;
    let body = json(&analytics.bytes)?;
    let mut shown: Vec<&str> = body["students"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|student| student["name"].as_str())
        .collect();
    shown.sort_unstable();
    assert_eq!(shown, ["Generated Student 1", "Generated Student 2"]);
    Ok(())
}

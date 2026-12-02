use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::persona::Persona::{Admin, Faculty};

use crate::support::{Host, Session, TestResult, roster};

async fn assign(host: &Host, admin: &Session, batch: &str, faculty: &Session) -> TestResult {
    let answer = host
        .send(
            Some(admin),
            Method::PUT,
            &format!("/api/people/cohorts/{batch}/faculty/{}", faculty.user_id),
            None,
        )
        .await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT, "{}", answer.text);
    Ok(())
}

#[tokio::test]
async fn a_faculty_member_sees_only_the_batches_assigned_to_them() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let priya = host.sign_in(Faculty, "Priya Nair").await?;
    let ravi = host.sign_in(Faculty, "Ravi Kumar").await?;
    let first = host.create_batch(&admin, "Year 3 Batch 1").await?;
    let second = host.create_batch(&admin, "Year 3 Batch 2").await?;
    let third = host.create_batch(&admin, "Year 2 Batch 4").await?;
    assign(&host, &admin, &first, &priya).await?;
    assign(&host, &admin, &third, &priya).await?;
    assign(&host, &admin, &second, &ravi).await?;

    let taught = host
        .send(
            Some(&priya),
            Method::GET,
            "/api/people/teaching/cohorts",
            None,
        )
        .await?
        .json()?;

    let names: Vec<&str> = taught["cohorts"]
        .as_array()
        .ok_or("no cohorts array")?
        .iter()
        .filter_map(|cohort| cohort["name"].as_str())
        .collect();
    assert_eq!(names, ["Year 2 Batch 4", "Year 3 Batch 1"]);
    Ok(())
}

#[tokio::test]
async fn a_faculty_member_reads_the_roster_of_their_own_batch() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let priya = host.sign_in(Faculty, "Priya Nair").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;
    assign(&host, &admin, &batch, &priya).await?;
    host.send(
        Some(&admin),
        Method::POST,
        &format!("/api/people/cohorts/{batch}/roster"),
        Some(&roster(&[(
            "R23CS0101",
            "Diya Patel",
            "diya.patel@example.edu",
        )])),
    )
    .await?;

    let answer = host
        .send(
            Some(&priya),
            Method::GET,
            &format!("/api/people/teaching/cohorts/{batch}"),
            None,
        )
        .await?;

    assert_eq!(answer.status, StatusCode::OK);
    let view = answer.json()?;
    assert_eq!(view["cohort"]["name"], "Year 3 Batch 1");
    assert_eq!(
        view["enrolments"],
        json!([{ "roll_number": "R23CS0101", "display_name": "Diya Patel", "email": "diya.patel@example.edu" }])
    );
    Ok(())
}

#[tokio::test]
async fn a_faculty_member_cannot_read_another_teachers_batch() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let priya = host.sign_in(Faculty, "Priya Nair").await?;
    let ravi = host.sign_in(Faculty, "Ravi Kumar").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 2").await?;
    assign(&host, &admin, &batch, &ravi).await?;

    let answer = host
        .send(
            Some(&priya),
            Method::GET,
            &format!("/api/people/teaching/cohorts/{batch}"),
            None,
        )
        .await?;

    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    assert_eq!(
        answer.json()?["message"],
        "You do not teach Year 3 Batch 2. Ask the AI Lab administrators to add you."
    );
    Ok(())
}

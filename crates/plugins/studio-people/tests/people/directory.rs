use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona::{Admin, Faculty, Student};

use studio_people::People;

use crate::support::{Host, TestResult};

fn listed<'a>(people: &'a Value, name: &str) -> Option<&'a Value> {
    people["users"]
        .as_array()?
        .iter()
        .find(|person| person["display_name"] == name)
}

#[tokio::test]
async fn an_admin_adds_a_person_before_their_first_sign_in() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let faculty_role = host.role_id("faculty").await?;
    let person =
        json!({ "display_name": "Meera Iyer", "email": "Meera@example.edu", "role": faculty_role });

    let added = host
        .send(
            Some(&admin),
            Method::POST,
            "/api/people/users",
            Some(&person),
        )
        .await?;
    let again = host
        .send(
            Some(&admin),
            Method::POST,
            "/api/people/users",
            Some(&person),
        )
        .await?;
    let nameless = host
        .send(
            Some(&admin),
            Method::POST,
            "/api/people/users",
            Some(&json!({ "display_name": " ", "email": "x@example.edu", "role": faculty_role })),
        )
        .await?;

    assert_eq!(added.status, StatusCode::CREATED, "{}", added.text);
    assert_eq!(again.status, StatusCode::CONFLICT, "{}", again.text);
    assert_eq!(nameless.status, StatusCode::UNPROCESSABLE_ENTITY);
    let people = host
        .send(Some(&admin), Method::GET, "/api/people/users", None)
        .await?
        .json()?;
    let meera = listed(&people, "Meera Iyer").ok_or("Meera is not listed")?;
    assert_eq!(meera["id"], added.json()?["id"]);
    assert_eq!(meera["email"], "Meera@example.edu");
    assert_eq!(meera["roles"][0]["key"], "faculty");
    assert_eq!(meera["signed_in_at"], Value::Null);
    assert_eq!(meera["disabled_at"], Value::Null);
    Ok(())
}

#[tokio::test]
async fn disabling_a_person_signs_them_out_until_an_admin_enables_them() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let student = host.sign_in(Student, "Fixture Student").await?;
    let switch = format!("/api/people/users/{}/disabled", student.user_id);

    let disabled = host
        .send(
            Some(&admin),
            Method::PUT,
            &switch,
            Some(&json!({ "disabled": true })),
        )
        .await?;
    let shut_out = host
        .send(Some(&student), Method::GET, "/api/auth/me", None)
        .await?;
    let people = host
        .send(Some(&admin), Method::GET, "/api/people/users", None)
        .await?
        .json()?;

    assert_eq!(disabled.status, StatusCode::NO_CONTENT, "{}", disabled.text);
    assert_eq!(shut_out.status, StatusCode::UNAUTHORIZED);
    let listed = listed(&people, "Fixture Student").ok_or("the student is not listed")?;
    assert!(listed["disabled_at"].is_string());
    assert!(listed["signed_in_at"].is_string());

    let enabled = host
        .send(
            Some(&admin),
            Method::PUT,
            &switch,
            Some(&json!({ "disabled": false })),
        )
        .await?;
    assert_eq!(enabled.status, StatusCode::NO_CONTENT);
    let back = host.sign_in_again(&student).await?;
    assert_eq!(
        host.send(Some(&back), Method::GET, "/api/auth/me", None)
            .await?
            .status,
        StatusCode::OK
    );
    Ok(())
}

#[tokio::test]
async fn with_cluster_access_people_cannot_be_disabled_around_their_rancher_account() -> TestResult
{
    let host = Host::serving(People::with_cluster_access()).await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let student = host.sign_in(Student, "Fixture Student").await?;

    let switched = host
        .send(
            Some(&admin),
            Method::PUT,
            &format!("/api/people/users/{}/disabled", student.user_id),
            Some(&json!({ "disabled": true })),
        )
        .await?;

    assert_ne!(switched.status, StatusCode::NO_CONTENT);
    assert!(switched.status.is_client_error(), "{}", switched.status);
    assert_eq!(
        host.send(Some(&student), Method::GET, "/api/auth/me", None)
            .await?
            .status,
        StatusCode::OK
    );
    Ok(())
}

#[tokio::test]
async fn an_admin_cannot_disable_themselves_or_someone_who_is_not_there() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;

    let yourself = host
        .send(
            Some(&admin),
            Method::PUT,
            &format!("/api/people/users/{}/disabled", admin.user_id),
            Some(&json!({ "disabled": true })),
        )
        .await?;
    let nobody = host
        .send(
            Some(&admin),
            Method::PUT,
            "/api/people/users/0190d1a0-0000-7000-8000-000000000009/disabled",
            Some(&json!({ "disabled": true })),
        )
        .await?;

    assert_eq!(yourself.status, StatusCode::CONFLICT, "{}", yourself.text);
    assert_eq!(nobody.status, StatusCode::NOT_FOUND, "{}", nobody.text);
    assert_eq!(
        host.send(Some(&admin), Method::GET, "/api/people/users", None)
            .await?
            .status,
        StatusCode::OK
    );
    Ok(())
}

#[tokio::test]
async fn disabling_a_person_ends_their_access_at_once_and_keeps_their_work() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let priya = host.sign_in(Faculty, "Fixture Mentor").await?;
    let asked = host
        .send(
            Some(&priya),
            Method::POST,
            "/api/people/batch-requests",
            Some(&json!({ "note": "Generated test note" })),
        )
        .await?;
    assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.text);

    let disabled = host
        .send(
            Some(&admin),
            Method::PUT,
            &format!("/api/people/users/{}/disabled", priya.user_id),
            Some(&json!({ "disabled": true })),
        )
        .await?;
    let shut_out = host
        .send(
            Some(&priya),
            Method::GET,
            "/api/people/batch-requests/mine",
            None,
        )
        .await?;
    let told = host.heard(&host.disabled).await?;
    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions WHERE user_id = $1")
        .bind(priya.user_id)
        .fetch_one(host.pool())
        .await?;
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM people_batch_requests WHERE user_id = $1")
            .bind(priya.user_id)
            .fetch_one(host.pool())
            .await?;

    assert_eq!(disabled.status, StatusCode::NO_CONTENT, "{}", disabled.text);
    assert_eq!(shut_out.status, StatusCode::UNAUTHORIZED);
    assert_eq!(sessions, 0);
    assert_eq!(kept, 1);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].user.as_uuid(), priya.user_id);
    Ok(())
}

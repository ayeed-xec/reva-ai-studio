use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona::{self, Admin, Faculty, Researcher, Student};

use crate::support::{Host, Session, TestResult, roster};

struct PeopleRoute {
    method: Method,
    path: String,
    body: Option<Value>,
    allowed: &'static [Persona],
}

fn people_routes(batch: &str, faculty: &Session, student_role: &str) -> Vec<PeopleRoute> {
    let route = |method, path: String, body, allowed| PeopleRoute {
        method,
        path,
        body,
        allowed,
    };
    let upload = roster(&[(
        "R23CS0001",
        "Fixture Student",
        "fixture.student@example.edu",
    )]);
    let assignment = format!("/api/people/cohorts/{batch}/faculty/{}", faculty.user_id);
    vec![
        route(Method::GET, "/api/people/users".into(), None, &[Admin]),
        route(
            Method::POST,
            "/api/people/users".into(),
            Some(
                json!({ "display_name": "Fixture Newcomer", "email": "newcomer@example.edu", "role": student_role }),
            ),
            &[Admin],
        ),
        route(
            Method::PUT,
            format!("/api/people/users/{}/disabled", faculty.user_id),
            Some(json!({ "disabled": false })),
            &[Admin],
        ),
        route(Method::GET, "/api/people/faculty".into(), None, &[Admin]),
        route(Method::GET, "/api/people/cohorts".into(), None, &[Admin]),
        route(
            Method::POST,
            "/api/people/cohorts".into(),
            Some(json!({ "name": "Year 2 Batch 4", "programme": "CSE AIDS", "year_of_study": 2 })),
            &[Admin],
        ),
        route(
            Method::GET,
            format!("/api/people/cohorts/{batch}"),
            None,
            &[Admin],
        ),
        route(
            Method::POST,
            format!("/api/people/cohorts/{batch}/roster/preview"),
            Some(upload.clone()),
            &[Admin],
        ),
        route(
            Method::POST,
            format!("/api/people/cohorts/{batch}/roster"),
            Some(upload.clone()),
            &[Admin],
        ),
        route(Method::PUT, assignment.clone(), None, &[Admin]),
        route(Method::DELETE, assignment, None, &[Admin]),
        route(
            Method::GET,
            "/api/people/teaching/cohorts".into(),
            None,
            &[Faculty],
        ),
        route(
            Method::GET,
            format!("/api/people/teaching/cohorts/{batch}"),
            None,
            &[Faculty],
        ),
        route(
            Method::POST,
            format!("/api/people/teaching/cohorts/{batch}/roster/preview"),
            Some(upload.clone()),
            &[Faculty],
        ),
        route(
            Method::POST,
            format!("/api/people/teaching/cohorts/{batch}/roster"),
            Some(upload),
            &[Faculty],
        ),
    ]
}

#[tokio::test]
async fn each_people_route_answers_only_the_personas_it_is_for() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let faculty = host.sign_in(Faculty, "Fixture Faculty").await?;
    let sessions = [
        (Student, host.sign_in(Student, "Fixture Student").await?),
        (
            Researcher,
            host.sign_in(Researcher, "Fixture Researcher").await?,
        ),
        (Faculty, faculty),
        (Admin, admin),
    ];
    let batch = host.create_batch(&sessions[3].1, "Year 3 Batch 1").await?;
    let student_role = host.role_id("student").await?;
    let assign = format!(
        "/api/people/cohorts/{batch}/faculty/{}",
        sessions[2].1.user_id
    );
    host.send(Some(&sessions[3].1), Method::PUT, &assign, None)
        .await?;

    for (persona, session) in &sessions {
        for route in people_routes(&batch, &sessions[2].1, &student_role) {
            let answer = host
                .send(
                    Some(session),
                    route.method.clone(),
                    &route.path,
                    route.body.as_ref(),
                )
                .await?;
            if route.allowed.contains(persona) {
                assert!(
                    answer.status.is_success(),
                    "{persona:?} {} {}: {} {}",
                    route.method,
                    route.path,
                    answer.status,
                    answer.text
                );
            } else {
                assert_eq!(
                    answer.status,
                    StatusCode::FORBIDDEN,
                    "{persona:?} {} {}",
                    route.method,
                    route.path
                );
            }
        }
        host.send(Some(&sessions[3].1), Method::PUT, &assign, None)
            .await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_student_reaches_none_of_it_and_changes_nothing() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let faculty = host.sign_in(Faculty, "Fixture Faculty").await?;
    let student = host.sign_in(Student, "Fixture Student").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;
    let student_role = host.role_id("student").await?;

    for route in people_routes(&batch, &faculty, &student_role) {
        let answer = host
            .send(
                Some(&student),
                route.method.clone(),
                &route.path,
                route.body.as_ref(),
            )
            .await?;
        assert_eq!(
            answer.status,
            StatusCode::FORBIDDEN,
            "{} {}",
            route.method,
            route.path
        );
    }

    let roster = host
        .send(
            Some(&admin),
            Method::GET,
            &format!("/api/people/cohorts/{batch}"),
            None,
        )
        .await?
        .json()?;
    assert_eq!(roster["enrolments"], json!([]));
    assert_eq!(roster["cohort"]["faculty"], json!([]));
    let batches = host
        .send(Some(&admin), Method::GET, "/api/people/cohorts", None)
        .await?
        .json()?;
    assert_eq!(batches["cohorts"].as_array().map(Vec::len), Some(1));
    Ok(())
}

#[tokio::test]
async fn a_visitor_without_a_session_is_asked_to_sign_in() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let faculty = host.sign_in(Faculty, "Fixture Faculty").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;
    let student_role = host.role_id("student").await?;

    for route in people_routes(&batch, &faculty, &student_role) {
        let answer = host
            .send(None, route.method.clone(), &route.path, route.body.as_ref())
            .await?;
        assert_eq!(
            answer.status,
            StatusCode::UNAUTHORIZED,
            "{} {}",
            route.method,
            route.path
        );
    }
    Ok(())
}

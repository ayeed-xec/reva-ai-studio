use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::persona::Persona::{Admin, Faculty, Researcher, Student};

use crate::support::{Host, TestResult};

#[tokio::test]
async fn only_an_admin_and_the_mentor_can_read_or_change_staff_details() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let mentor = host.sign_in(Faculty, "Fixture Mentor").await?;
    let other = host.sign_in(Faculty, "Fixture Other Mentor").await?;
    let student = host.sign_in(Student, "Fixture Student").await?;
    let researcher = host.sign_in(Researcher, "Fixture Researcher").await?;
    let theirs = format!("/api/people/users/{}/staff-details", mentor.user_id);
    let details = json!({ "employee_id": "EMP-0042", "department": "Computer Science", "phone": "+91 90000 00001" });

    let saved = host
        .send(
            Some(&mentor),
            Method::PUT,
            "/api/people/me/staff-details",
            Some(&details),
        )
        .await?;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    assert_eq!(saved.json()?, details);

    let read = host.send(Some(&admin), Method::GET, &theirs, None).await?;
    assert_eq!(read.status, StatusCode::OK, "{}", read.text);
    assert_eq!(read.json()?, details);

    for outsider in [&other, &student, &researcher] {
        let read = host
            .send(Some(outsider), Method::GET, &theirs, None)
            .await?;
        assert_eq!(read.status, StatusCode::FORBIDDEN, "{}", read.text);
        let write = host
            .send(
                Some(outsider),
                Method::PUT,
                &theirs,
                Some(&json!({ "phone": "9000000002" })),
            )
            .await?;
        assert_eq!(write.status, StatusCode::FORBIDDEN, "{}", write.text);
        assert!(!read.text.contains("90000"));
    }
    let other_own = host
        .send(
            Some(&other),
            Method::GET,
            "/api/people/me/staff-details",
            None,
        )
        .await?;
    assert_eq!(
        other_own.json()?,
        json!({ "employee_id": null, "department": null, "phone": null })
    );
    for learner in [&student, &researcher] {
        let own = host
            .send(
                Some(learner),
                Method::GET,
                "/api/people/me/staff-details",
                None,
            )
            .await?;
        assert_eq!(own.status, StatusCode::FORBIDDEN, "{}", own.text);
    }
    let anonymous = host.send(None, Method::GET, &theirs, None).await?;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);

    let changed = json!({ "employee_id": "EMP-0043", "department": "Data Science", "phone": "" });
    let by_admin = host
        .send(Some(&admin), Method::PUT, &theirs, Some(&changed))
        .await?;
    assert_eq!(by_admin.status, StatusCode::OK, "{}", by_admin.text);
    let own = host
        .send(
            Some(&mentor),
            Method::GET,
            "/api/people/me/staff-details",
            None,
        )
        .await?;
    assert_eq!(
        own.json()?,
        json!({ "employee_id": "EMP-0043", "department": "Data Science", "phone": null })
    );
    Ok(())
}

#[tokio::test]
async fn staff_details_are_checked_and_kept_for_mentors_only() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let mentor = host.sign_in(Faculty, "Fixture Mentor").await?;
    let student = host.sign_in(Student, "Fixture Student").await?;

    for bad in [
        json!({ "employee_id": "EMP 42" }),
        json!({ "department": "x".repeat(101) }),
        json!({ "phone": "call me" }),
        json!({ "phone": "123" }),
        json!({ "nickname": "Priya" }),
    ] {
        let answer = host
            .send(
                Some(&mentor),
                Method::PUT,
                "/api/people/me/staff-details",
                Some(&bad),
            )
            .await?;
        assert!(
            answer.status.is_client_error(),
            "{bad} gave {}",
            answer.status
        );
    }
    let student_details = host
        .send(
            Some(&admin),
            Method::PUT,
            &format!("/api/people/users/{}/staff-details", student.user_id),
            Some(&json!({ "employee_id": "EMP-1" })),
        )
        .await?;
    assert_eq!(student_details.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(student_details.text.contains("not_faculty"));
    Ok(())
}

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

type AuditRow = (
    Option<uuid::Uuid>,
    Option<uuid::Uuid>,
    String,
    String,
    String,
);

#[tokio::test]
async fn every_staff_details_change_is_audited_with_old_and_new_values() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let mentor = host.sign_in(Faculty, "Fixture Mentor").await?;
    let theirs = format!("/api/people/users/{}/staff-details", mentor.user_id);
    let first =
        json!({ "employee_id": "EMP-0042", "department": "Physics", "phone": "+91 90000 00001" });
    let saved = host
        .send(
            Some(&mentor),
            Method::PUT,
            "/api/people/me/staff-details",
            Some(&first),
        )
        .await?;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    let changed = json!({ "employee_id": "EMP-0042", "department": "Chemistry", "phone": null });
    let saved = host
        .send(Some(&admin), Method::PUT, &theirs, Some(&changed))
        .await?;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    let again = host
        .send(Some(&admin), Method::PUT, &theirs, Some(&changed))
        .await?;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text);

    let rows: Vec<AuditRow> = sqlx::query_as(
        "SELECT e.actor_id, d.target_user, d.detail, e.request_id, e.path
         FROM audit_events e JOIN audit_details d ON d.audit_id = e.id
         WHERE e.method = 'STAFF_DETAILS' ORDER BY e.created_at, d.detail",
    )
    .fetch_all(host.pool())
    .await?;
    assert_eq!(rows.len(), 2, "{rows:?}");
    let by = |who: uuid::Uuid| {
        rows.iter()
            .find(|row| row.0 == Some(who))
            .ok_or("missing audit row")
    };
    let (_, target, detail, request, path) = by(admin.user_id)?;
    assert_eq!(*target, Some(mentor.user_id));
    assert_eq!(
        detail,
        "Changed staff details: Department: Physics → Chemistry; Phone: +91 90000 00001 → (blank)"
    );
    assert_ne!(request, "");
    assert_eq!(path, &theirs);
    assert!(
        by(mentor.user_id)?
            .2
            .contains("Employee ID: (blank) → EMP-0042")
    );
    Ok(())
}

#[tokio::test]
async fn first_time_saves_racing_each_other_log_the_value_the_other_wrote() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let mentor = host.sign_in(Faculty, "Fixture Mentor").await?;
    let theirs = format!("/api/people/users/{}/staff-details", mentor.user_id);
    let mine = json!({ "employee_id": "EMP-0001", "department": "Physics", "phone": null });
    let admins = json!({ "employee_id": "EMP-0002", "department": "Chemistry", "phone": null });

    let (by_mentor, by_admin) = tokio::join!(
        host.send(
            Some(&mentor),
            Method::PUT,
            "/api/people/me/staff-details",
            Some(&mine),
        ),
        host.send(Some(&admin), Method::PUT, &theirs, Some(&admins)),
    );
    assert_eq!(by_mentor?.status, StatusCode::OK);
    assert_eq!(by_admin?.status, StatusCode::OK);

    let details: Vec<String> = sqlx::query_scalar(
        "SELECT d.detail FROM audit_events e JOIN audit_details d ON d.audit_id = e.id
         WHERE e.method = 'STAFF_DETAILS' AND d.target_user = $1",
    )
    .bind(mentor.user_id)
    .fetch_all(host.pool())
    .await?;
    assert_eq!(details.len(), 2, "{details:?}");
    let from_blank = details
        .iter()
        .filter(|detail| detail.contains("Employee ID: (blank)"))
        .count();
    assert_eq!(from_blank, 1, "{details:?}");
    assert!(
        details
            .iter()
            .any(|detail| detail.contains("EMP-0001 → EMP-0002")
                || detail.contains("EMP-0002 → EMP-0001")),
        "{details:?}"
    );
    Ok(())
}

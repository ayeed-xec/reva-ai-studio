use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use studio_auth::persona::Persona::{Faculty, Student};
use studio_db::store;

use crate::submissions::release;
use crate::support::{
    ASSIGNMENT, Answer, Class, Person, TestResult, class, expect, grader, notebook, setup,
};

const PARTIAL: &str = "accuracy = 0.42\nprint(accuracy)";

async fn graded(class: &Class, student: &Person) -> Result<String, Box<dyn std::error::Error>> {
    let submission = class.submit(student, &notebook(PARTIAL, None)).await?;
    class.grade_everything_queued().await?;
    Ok(submission)
}

async fn adjust(
    class: &Class,
    faculty: &Person,
    submission: &str,
    body: &Value,
) -> Result<Answer, Box<dyn std::error::Error>> {
    class
        .send(
            Some(faculty),
            Method::POST,
            &format!("/api/grading/submissions/{submission}/override"),
            Some(body),
        )
        .await
}

#[tokio::test]
async fn an_override_is_in_the_audit_log_with_the_reason() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.person(Faculty, "Priya Nair").await?;
    let student = class.person(Student, "Aarav Sharma").await?;
    class.set_up(&faculty, 60).await?;
    let submission = graded(&class, &student).await?;
    let reason = "The dataset path in the lab bundle was wrong; training code is correct.";

    let answer = adjust(
        &class,
        &faculty,
        &submission,
        &json!({ "points": 3, "reason": reason }),
    )
    .await?;

    expect(&answer, StatusCode::OK)?;
    let request_id = answer.request_id()?;
    let audited = store::audit_by_request(class.pool(), request_id).await?;
    assert_eq!(audited.len(), 1);
    assert_eq!(audited[0].actor, Some(faculty.id));
    assert_eq!(
        audited[0].path,
        format!("/api/grading/submissions/{submission}/override")
    );
    assert_eq!(audited[0].status, Some(200));
    let recorded: String =
        sqlx::query_scalar("SELECT reason FROM grading_overrides WHERE request_id = $1")
            .bind(request_id)
            .fetch_one(class.pool())
            .await?;
    assert_eq!(recorded, reason);
    let detail = answer.json()?;
    assert_eq!(detail["points"], 3);
    assert_eq!(detail["points_from_checks"], 1);
    assert_eq!(detail["adjustments"][0]["reviewer_name"], "Priya Nair");
    Ok(())
}

#[tokio::test]
async fn a_student_sees_the_changed_score_and_its_reason_after_release() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.person(Faculty, "Priya Nair").await?;
    let student = class.person(Student, "Aarav Sharma").await?;
    class.set_up(&faculty, 60).await?;
    let submission = graded(&class, &student).await?;
    let reason = "Accepted the late fix to cell 3 agreed in class.";
    adjust(
        &class,
        &faculty,
        &submission,
        &json!({ "points": 2, "reason": reason }),
    )
    .await?;
    release(&class, &faculty).await?;

    let mine = class
        .send(
            Some(&student),
            Method::GET,
            &format!("/api/grading/my/assignments/{ASSIGNMENT}"),
            None,
        )
        .await?
        .json()?;

    assert_eq!(
        mine["submissions"][0]["score"],
        json!({ "points": 2, "points_possible": 3 })
    );
    assert_eq!(mine["result"]["adjustments"][0]["reason"], reason);
    Ok(())
}

#[tokio::test]
async fn an_override_without_a_reason_or_above_the_total_changes_nothing() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.person(Faculty, "Priya Nair").await?;
    let student = class.person(Student, "Aarav Sharma").await?;
    class.set_up(&faculty, 60).await?;
    let submission = graded(&class, &student).await?;

    let blank = adjust(
        &class,
        &faculty,
        &submission,
        &json!({ "points": 3, "reason": "  " }),
    )
    .await?;
    let too_many = adjust(
        &class,
        &faculty,
        &submission,
        &json!({ "points": 4, "reason": "Bonus for extra analysis." }),
    )
    .await?;

    expect(&blank, StatusCode::UNPROCESSABLE_ENTITY)?;
    expect(&too_many, StatusCode::UNPROCESSABLE_ENTITY)?;
    assert!(too_many.text.contains("between 0 and 3"));
    let detail = class
        .send(
            Some(&faculty),
            Method::GET,
            &format!("/api/grading/submissions/{submission}"),
            None,
        )
        .await?
        .json()?;
    assert_eq!(detail["points"], 1);
    assert_eq!(detail["adjusted"], false);
    Ok(())
}

#[tokio::test]
async fn the_export_has_one_row_per_student_with_the_latest_score() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.person(Faculty, "Priya Nair").await?;
    let first = class.person(Student, "Aarav Sharma").await?;
    let second = class.person(Student, "Meera Iyer").await?;
    class.set_up(&faculty, 60).await?;
    graded(&class, &first).await?;
    class.clock.advance(time::Duration::minutes(5));
    class
        .submit(
            &first,
            &notebook("model.fit(x, y)\nprint(model.score(x, y))", None),
        )
        .await?;
    graded(&class, &second).await?;

    let answer = class
        .send(
            Some(&faculty),
            Method::GET,
            &format!("/api/grading/assignments/{ASSIGNMENT}/grades.csv"),
            None,
        )
        .await?;

    expect(&answer, StatusCode::OK)?;
    assert_eq!(
        answer
            .headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("text/csv; charset=utf-8")
    );
    let lines: Vec<&str> = answer.text.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].starts_with("student,student_id,submission_id"));
    assert!(lines[1].starts_with("Aarav Sharma,"));
    assert!(lines[1].ends_with(",graded,3,3,3,no"));
    assert!(lines[2].starts_with("Meera Iyer,"));
    assert!(lines[2].ends_with(",graded,1,1,3,no"));
    Ok(())
}

#[tokio::test]
async fn students_cannot_review_and_faculty_cannot_submit() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.person(Faculty, "Priya Nair").await?;
    let student = class.person(Student, "Aarav Sharma").await?;
    class.set_up(&faculty, 60).await?;

    let reviewing = class
        .send(
            Some(&student),
            Method::GET,
            &format!("/api/grading/assignments/{ASSIGNMENT}/submissions"),
            None,
        )
        .await?;
    let submitting = class
        .send(
            Some(&faculty),
            Method::POST,
            &format!("/api/grading/my/assignments/{ASSIGNMENT}/submissions"),
            Some(&notebook(PARTIAL, None)),
        )
        .await?;

    expect(&reviewing, StatusCode::FORBIDDEN)?;
    expect(&submitting, StatusCode::FORBIDDEN)?;
    Ok(())
}

#[tokio::test]
async fn a_setup_outside_the_time_limit_range_is_refused() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.person(Faculty, "Priya Nair").await?;

    let answer = class
        .send(
            Some(&faculty),
            Method::PUT,
            &format!("/api/grading/assignments/{ASSIGNMENT}"),
            Some(&setup(600)),
        )
        .await?;

    expect(&answer, StatusCode::UNPROCESSABLE_ENTITY)?;
    assert!(answer.text.contains("between 10 and 180 seconds"));
    Ok(())
}

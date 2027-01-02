use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use studio_auth::persona::Persona;
use studio_db::store;
use studio_plugin::Clock;

use crate::submissions::release;
use crate::support::{
    ASSIGNMENT, Answer, BATCH, CHECKS, Class, OTHER_BATCH, Person, TestResult, class, expect,
    grader, notebook, setup,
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
    let faculty = class.teacher("Priya Nair").await?;
    let student = class.student("Aarav Sharma").await?;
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
    let faculty = class.teacher("Priya Nair").await?;
    let student = class.student("Aarav Sharma").await?;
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
    let faculty = class.teacher("Priya Nair").await?;
    let student = class.student("Aarav Sharma").await?;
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
async fn the_export_lists_the_whole_class_with_the_latest_score() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.teacher("Priya Nair").await?;
    let first = class.student("Aarav Sharma").await?;
    let second = class.student("Meera Iyer").await?;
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

    class.enrol_without_account("=1+1", "R900")?;
    let left = class.student_of("Left Early", OTHER_BATCH).await?;
    earlier_submission(&class, &left).await?;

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
    assert_eq!(lines.len(), 5);
    assert!(lines[0].starts_with(
        "roll_number,student,email,status,points,points_possible,released,submitted_at,late,"
    ));
    let line = |name: &str| lines.iter().find(|line| line.contains(name)).copied();
    let aarav = line("Aarav Sharma").ok_or("no row for Aarav")?;
    assert!(
        aarav.contains(",aarav.sharma@reva.example,graded,3,3,no,"),
        "{aarav}"
    );
    assert!(aarav.contains(",no,3,no,graded,yes,"), "{aarav}");
    let meera = line("Meera Iyer").ok_or("no row for Meera")?;
    assert!(
        meera.contains(",meera.iyer@reva.example,graded,1,3,no,"),
        "{meera}"
    );
    assert!(
        answer
            .text
            .contains("R900,'=1+1,'=1+1@reva.example,not submitted,,3,no,,,,,,yes,,\r\n"),
        "{}",
        answer.text
    );
    assert!(lines[4].starts_with(",Left Early,"), "{}", lines[4]);
    assert!(lines[4].contains(",late,,3,no,"), "{}", lines[4]);
    Ok(())
}

#[tokio::test]
async fn the_batch_export_has_a_column_per_lab_and_a_total() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.teacher("Priya Nair").await?;
    let outsider = class.person(Persona::Faculty, "Ravi Kumar").await?;
    let student = class.student("Aarav Sharma").await?;
    class.enrol_without_account("Meera Iyer", "R900")?;
    class.set_up(&faculty, 60).await?;
    class
        .publish("0193a5d2-7c4e-7a10-9f00-0000000000f2", BATCH, CHECKS)
        .await?;
    graded(&class, &student).await?;
    let path = format!("/api/grading/batches/{BATCH}/grades.csv");

    let answer = class.send(Some(&faculty), Method::GET, &path, None).await?;
    let refused = class
        .send(Some(&outsider), Method::GET, &path, None)
        .await?;
    let by_student = class.send(Some(&student), Method::GET, &path, None).await?;

    expect(&answer, StatusCode::OK)?;
    expect(&refused, StatusCode::FORBIDDEN)?;
    expect(&by_student, StatusCode::FORBIDDEN)?;
    let lines: Vec<&str> = answer.text.lines().collect();
    assert_eq!(lines.len(), 3, "{}", answer.text);
    assert!(lines[0].starts_with("roll_number,student,email,enrolled,"));
    assert_eq!(lines[0].matches("(out of 3, not released)").count(), 2);
    assert!(lines[0].ends_with(",total,total_possible,percentage"));
    assert!(answer.text.contains("not submitted"));
    let meera = lines
        .iter()
        .find(|line| line.starts_with("R900,"))
        .ok_or("no row for Meera")?;
    assert!(
        meera.ends_with(",yes,not submitted,not submitted,0,6,0.0"),
        "{meera}"
    );
    let aarav = lines
        .iter()
        .find(|line| line.contains("Aarav"))
        .ok_or("no row for Aarav")?;
    assert!(aarav.contains("not submitted"), "{aarav}");
    assert!(aarav.contains(",6,"), "{aarav}");
    Ok(())
}

#[tokio::test]
async fn someone_no_longer_in_the_batch_keeps_their_work_but_cannot_hand_in_more() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.teacher("Priya Nair").await?;
    let left = class.student_of("Left Early", OTHER_BATCH).await?;
    class.set_up(&faculty, 60).await?;
    earlier_submission(&class, &left).await?;

    let mine = class
        .send(
            Some(&left),
            Method::GET,
            "/api/grading/my/assignments",
            None,
        )
        .await?;
    let refused = class
        .send(
            Some(&left),
            Method::POST,
            &format!("/api/grading/my/assignments/{ASSIGNMENT}/submissions"),
            Some(&notebook(PARTIAL, None)),
        )
        .await?;

    assert!(mine.text.contains(ASSIGNMENT), "{}", mine.text);
    expect(&refused, StatusCode::NOT_FOUND)
}

async fn earlier_submission(class: &Class, student: &Person) -> TestResult {
    sqlx::query(
        "INSERT INTO grading_submissions
             (id, assignment_id, student_id, notebook_key, state, late, created_at, updated_at)
         VALUES (gen_random_uuid(), $1, $2, 'grading/earlier.ipynb', 'queued', true, $3, $3)",
    )
    .bind(uuid::Uuid::parse_str(ASSIGNMENT)?)
    .bind(student.id)
    .bind(class.clock.now())
    .execute(class.pool())
    .await?;
    Ok(())
}

#[tokio::test]
async fn students_cannot_review_and_faculty_cannot_submit() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.teacher("Priya Nair").await?;
    let student = class.student("Aarav Sharma").await?;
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
    let faculty = class.teacher("Priya Nair").await?;
    class.publish(ASSIGNMENT, BATCH, CHECKS).await?;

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

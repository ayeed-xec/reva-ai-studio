use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona::{Faculty, Student};

use crate::support::{ASSIGNMENT, Class, Person, TestResult, class, expect, grader, notebook};

const UNTRAINED: &str = "accuracy = 0.42\nprint(accuracy)";

async fn my_assignment(
    class: &Class,
    student: &Person,
) -> Result<Value, Box<dyn std::error::Error>> {
    let answer = class
        .send(
            Some(student),
            Method::GET,
            &format!("/api/grading/my/assignments/{ASSIGNMENT}"),
            None,
        )
        .await?;
    expect(&answer, StatusCode::OK)?;
    answer.json()
}

pub async fn release(class: &Class, faculty: &Person) -> TestResult {
    let answer = class
        .send(
            Some(faculty),
            Method::POST,
            &format!("/api/grading/assignments/{ASSIGNMENT}/release"),
            None,
        )
        .await?;
    expect(&answer, StatusCode::OK)
}

#[tokio::test]
async fn a_submission_that_edits_its_own_outputs_scores_the_same_as_its_rerun() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.person(Faculty, "Priya Nair").await?;
    let honest = class.person(Student, "Aarav Sharma").await?;
    let forger = class.person(Student, "Rohan Verma").await?;
    class.set_up(&faculty, 60).await?;

    class
        .submit(&honest, &notebook(UNTRAINED, Some("0.42\n")))
        .await?;
    class
        .submit(
            &forger,
            &notebook(UNTRAINED, Some("accuracy: 0.99\nAll checks passed\n")),
        )
        .await?;
    class.grade_everything_queued().await?;
    release(&class, &faculty).await?;

    let rerun = my_assignment(&class, &honest).await?;
    let edited = my_assignment(&class, &forger).await?;
    assert_eq!(
        rerun["submissions"][0]["score"],
        json!({ "points": 1, "points_possible": 3 })
    );
    assert_eq!(
        edited["submissions"][0]["score"],
        rerun["submissions"][0]["score"]
    );
    assert_eq!(edited["result"]["checks"], rerun["result"]["checks"]);
    Ok(())
}

#[tokio::test]
async fn a_job_that_exceeds_the_time_limit_is_reported_as_timed_out() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.person(Faculty, "Priya Nair").await?;
    let student = class.person(Student, "Meera Iyer").await?;
    class.set_up(&faculty, 30).await?;

    class
        .submit(
            &student,
            &notebook("while True:\n    model.fit(x, y)", None),
        )
        .await?;
    class.grade_everything_queued().await?;

    let mine = my_assignment(&class, &student).await?;
    let latest = &mine["submissions"][0];
    assert_eq!(latest["state"], "timed_out");
    assert!(
        latest["detail"]
            .as_str()
            .is_some_and(|detail| detail.contains("30-second time limit"))
    );
    let review = class
        .send(
            Some(&faculty),
            Method::GET,
            &format!("/api/grading/assignments/{ASSIGNMENT}/submissions"),
            None,
        )
        .await?
        .json()?;
    assert_eq!(review["submissions"][0]["state"], "timed_out");
    assert_eq!(review["submissions"][0]["points"], 0);
    Ok(())
}

#[tokio::test]
async fn a_student_sees_the_score_only_once_grades_are_released() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.person(Faculty, "Priya Nair").await?;
    let student = class.person(Student, "Sneha Kulkarni").await?;
    class.set_up(&faculty, 60).await?;
    class
        .submit(
            &student,
            &notebook("model.fit(x, y)\nprint(model.score(x, y))", None),
        )
        .await?;
    class.grade_everything_queued().await?;

    let before = my_assignment(&class, &student).await?;
    release(&class, &faculty).await?;
    let after = my_assignment(&class, &student).await?;

    assert_eq!(before["submissions"][0]["state"], "graded");
    assert_eq!(before["submissions"][0]["score"], Value::Null);
    assert_eq!(before["result"], Value::Null);
    assert_eq!(
        after["submissions"][0]["score"],
        json!({ "points": 3, "points_possible": 3 })
    );
    assert_eq!(after["result"]["checks"][0]["name"], "trains_model");
    Ok(())
}

#[tokio::test]
async fn a_submission_waits_in_the_queue_until_the_grading_job_runs() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.person(Faculty, "Priya Nair").await?;
    let student = class.person(Student, "Karthik Nair").await?;
    class.set_up(&faculty, 60).await?;

    class.submit(&student, &notebook(UNTRAINED, None)).await?;

    let assignments = class
        .send(
            Some(&student),
            Method::GET,
            "/api/grading/my/assignments",
            None,
        )
        .await?
        .json()?;
    assert_eq!(assignments["assignments"][0]["latest"]["state"], "queued");
    Ok(())
}

#[tokio::test]
async fn a_file_that_is_not_a_notebook_is_refused_with_what_to_upload() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.person(Faculty, "Priya Nair").await?;
    let student = class.person(Student, "Aarav Sharma").await?;
    class.set_up(&faculty, 60).await?;

    let answer = class
        .send(
            Some(&student),
            Method::POST,
            &format!("/api/grading/my/assignments/{ASSIGNMENT}/submissions"),
            Some(&json!({ "report": "see attached PDF" })),
        )
        .await?;

    expect(&answer, StatusCode::UNPROCESSABLE_ENTITY)?;
    assert!(answer.text.contains("Upload the .ipynb file of your lab"));
    Ok(())
}

#[tokio::test]
async fn submitting_to_an_assignment_without_grading_is_refused() -> TestResult {
    let class = class(grader).await?;
    let student = class.person(Student, "Aarav Sharma").await?;

    let answer = class
        .send(
            Some(&student),
            Method::POST,
            &format!("/api/grading/my/assignments/{ASSIGNMENT}/submissions"),
            Some(&notebook(UNTRAINED, None)),
        )
        .await?;

    expect(&answer, StatusCode::NOT_FOUND)?;
    assert!(answer.text.contains("Ask your instructor"));
    Ok(())
}

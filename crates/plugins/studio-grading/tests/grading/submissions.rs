use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_ports::grading::GradingOutcome;

use crate::support::{
    ASSIGNMENT, CHECKS, Class, Person, TestResult, class, expect, grader, notebook,
};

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
    let faculty = class.teacher("Priya Nair").await?;
    let honest = class.student("Aarav Sharma").await?;
    let forger = class.student("Rohan Verma").await?;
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
    let faculty = class.teacher("Priya Nair").await?;
    let student = class.student("Meera Iyer").await?;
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
    let faculty = class.teacher("Priya Nair").await?;
    let student = class.student("Sneha Kulkarni").await?;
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
    let faculty = class.teacher("Priya Nair").await?;
    let student = class.student("Karthik Nair").await?;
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
    let faculty = class.teacher("Priya Nair").await?;
    let student = class.student("Aarav Sharma").await?;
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
    let student = class.student("Aarav Sharma").await?;

    let answer = class
        .send(
            Some(&student),
            Method::POST,
            &format!("/api/grading/my/assignments/{ASSIGNMENT}/submissions"),
            Some(&notebook(UNTRAINED, None)),
        )
        .await?;

    expect(&answer, StatusCode::NOT_FOUND)?;
    assert!(answer.text.contains("ask your instructor"));
    Ok(())
}

#[tokio::test]
async fn a_submission_that_can_never_be_graded_ends_and_can_be_marked_by_hand() -> TestResult {
    let class = class(grader).await?;
    let faculty = class.teacher("Priya Nair").await?;
    let student = class.student("Aarav Sharma").await?;
    class.set_up(&faculty, 60).await?;
    let id = class.submit(&student, &notebook(UNTRAINED, None)).await?;
    sqlx::query("UPDATE grading_assignments SET checks_key = 'grading/missing.py'")
        .execute(class.pool())
        .await?;

    for _ in 0..10 {
        class.grade_everything_queued().await?;
        class.clock.advance(time::Duration::minutes(16));
    }
    let waiting = my_assignment(&class, &student).await?;
    for _ in 0..12 {
        class.grade_everything_queued().await?;
        class.clock.advance(time::Duration::minutes(16));
    }
    let (state, detail): (String, String) =
        sqlx::query_as("SELECT state::text, detail FROM grading_submissions")
            .fetch_one(class.pool())
            .await?;
    let marked = class
        .send(
            Some(&faculty),
            Method::POST,
            &format!("/api/grading/submissions/{id}/override"),
            Some(&json!({ "points": 2, "reason": "Marked by hand" })),
        )
        .await?;

    assert_eq!(waiting["submissions"][0]["state"], "queued", "{waiting}");
    assert_eq!(state, "stopped");
    assert!(detail.contains("Your work is kept"), "{detail}");
    expect(&marked, StatusCode::OK)
}

#[tokio::test]
async fn a_check_message_with_a_nul_character_is_still_recorded() -> TestResult {
    let class = class(|run| {
        let mut run = grader(run);
        if let GradingOutcome::Checked { checks, .. } = &mut run.outcome {
            for check in checks {
                check.message = "got 'a\0b'".to_owned();
            }
        }
        run
    })
    .await?;
    let faculty = class.teacher("Priya Nair").await?;
    let student = class.student("Aarav Sharma").await?;
    class.set_up(&faculty, 60).await?;
    class.submit(&student, &notebook(UNTRAINED, None)).await?;

    class.grade_everything_queued().await?;

    let (state, message): (String, String) = sqlx::query_as(
        "SELECT s.state::text, c.message FROM grading_submissions s
         JOIN grading_checks c ON c.submission_id = s.id LIMIT 1",
    )
    .fetch_one(class.pool())
    .await?;
    assert_eq!(state, "graded");
    assert_eq!(message, "got 'ab'");
    Ok(())
}

#[tokio::test]
async fn the_queued_set_up_creates_grading_and_a_correction_replaces_its_checks() -> TestResult {
    let class = class(grader).await?;
    let setting = "SELECT checks_key, points_possible FROM grading_assignments";
    class.queue_set_up("first", CHECKS, false).await?;
    class.grade_everything_queued().await?;
    let first: (String, i32) = sqlx::query_as(setting).fetch_one(class.pool()).await?;

    class.queue_set_up("again", CHECKS, false).await?;
    class.grade_everything_queued().await?;
    let again: (String, i32) = sqlx::query_as(setting).fetch_one(class.pool()).await?;

    class
        .queue_set_up("corrected", "def check_it(points=5):\n    pass\n", true)
        .await?;
    class.grade_everything_queued().await?;
    let corrected: (String, i32) = sqlx::query_as(setting).fetch_one(class.pool()).await?;

    assert_eq!(first.1, 3);
    assert_eq!(again, first);
    assert_eq!(corrected.1, 5);
    assert_ne!(corrected.0, first.0);
    Ok(())
}

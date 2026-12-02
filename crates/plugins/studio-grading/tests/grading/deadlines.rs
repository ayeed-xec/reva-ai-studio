use std::error::Error;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona;
use studio_plugin::Clock;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use crate::support::{
    ASSIGNMENT, Answer, BATCH, CHECKS, Class, LAB, Person, TestResult, class, expect, grader,
    notebook,
};

const WORK: &str = "model.fit(x, y)\nprint(model.score(x, y))";

async fn mine(class: &Class, student: &Person) -> Result<Value, Box<dyn Error>> {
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

async fn extend(
    class: &Class,
    by: &Person,
    student: &Person,
    due_at: OffsetDateTime,
) -> Result<Answer, Box<dyn Error>> {
    class
        .send(
            Some(by),
            Method::PUT,
            &format!(
                "/api/grading/assignments/{ASSIGNMENT}/extensions/{}",
                student.id
            ),
            Some(&json!({
                "due_at": due_at.format(&Rfc3339)?,
                "reason": "Was in hospital for three days; note seen."
            })),
        )
        .await
}

#[tokio::test]
async fn publishing_sets_up_grading_with_two_minutes_and_the_points_of_checks_py() -> TestResult {
    let class = class(grader).await?;
    let teacher = class.teacher("Asha Rao").await?;
    let published_at = class.clock.now();

    class
        .publish(
            ASSIGNMENT,
            BATCH,
            "def check_loads(points=4):\n    pass\n\ndef check_trains():\n    pass\n",
        )
        .await?;

    let list = class
        .send(
            Some(&teacher),
            Method::GET,
            "/api/grading/assignments",
            None,
        )
        .await?
        .json()?;
    let assignment = &list["assignments"][0];
    assert_eq!(assignment["assignment_id"], ASSIGNMENT);
    assert_eq!(assignment["lab_id"], LAB);
    assert_eq!(assignment["batch_id"], BATCH);
    assert_eq!(assignment["time_limit_seconds"], 120);
    assert_eq!(assignment["points_possible"], 5);
    assert_eq!(
        assignment["due_at"],
        (published_at + Duration::days(7)).format(&Rfc3339)?
    );
    Ok(())
}

#[tokio::test]
async fn a_late_submission_is_accepted_and_marked_late() -> TestResult {
    let class = class(grader).await?;
    let teacher = class.teacher("Asha Rao").await?;
    let early = class.student("Aarav Sharma").await?;
    let late = class.student("Meera Iyer").await?;
    class.publish(ASSIGNMENT, BATCH, CHECKS).await?;
    class.submit(&early, &notebook(WORK, None)).await?;
    class.clock.advance(Duration::days(8));

    class.submit(&late, &notebook(WORK, None)).await?;

    assert_eq!(mine(&class, &early).await?["submissions"][0]["late"], false);
    assert_eq!(mine(&class, &late).await?["submissions"][0]["late"], true);
    let sheet = class
        .send(
            Some(&teacher),
            Method::GET,
            &format!("/api/grading/assignments/{ASSIGNMENT}/submissions"),
            None,
        )
        .await?
        .json()?;
    let flags: Vec<(&str, bool)> = sheet["submissions"]
        .as_array()
        .ok_or("the sheet lists no submissions")?
        .iter()
        .filter_map(|row| Some((row["student_name"].as_str()?, row["late"].as_bool()?)))
        .collect();
    assert_eq!(flags, [("Aarav Sharma", false), ("Meera Iyer", true)]);
    Ok(())
}

#[tokio::test]
async fn an_extension_moves_one_students_due_date() -> TestResult {
    let class = class(grader).await?;
    let teacher = class.teacher("Asha Rao").await?;
    let extended = class.student("Aarav Sharma").await?;
    let other = class.student("Meera Iyer").await?;
    class.publish(ASSIGNMENT, BATCH, CHECKS).await?;
    let new_due = class.clock.now() + Duration::days(10);

    let granted = extend(&class, &teacher, &extended, new_due).await?;
    class.clock.advance(Duration::days(8));
    class.submit(&extended, &notebook(WORK, None)).await?;
    class.submit(&other, &notebook(WORK, None)).await?;

    expect(&granted, StatusCode::OK)?;
    assert_eq!(granted.json()?["granted_by_name"], "Asha Rao");
    let theirs = mine(&class, &extended).await?;
    assert_eq!(theirs["extension"]["due_at"], new_due.format(&Rfc3339)?);
    assert_eq!(theirs["submissions"][0]["late"], false);
    let others = mine(&class, &other).await?;
    assert_eq!(others["extension"], Value::Null);
    assert_eq!(others["submissions"][0]["late"], true);
    Ok(())
}

#[tokio::test]
async fn an_extension_must_end_after_the_due_date_and_be_given_by_a_teacher() -> TestResult {
    let class = class(grader).await?;
    let teacher = class.teacher("Asha Rao").await?;
    let assistant = class.person(Persona::Faculty, "Ravi Kumar").await?;
    class
        .assign(&assistant, "teaching_assistant", "batch", BATCH)
        .await?;
    let student = class.student("Aarav Sharma").await?;
    let stranger = class.person(Persona::Student, "Rohan Verma").await?;
    class.publish(ASSIGNMENT, BATCH, CHECKS).await?;
    let later = class.clock.now() + Duration::days(9);

    let too_early = extend(&class, &teacher, &student, class.clock.now()).await?;
    let by_assistant = extend(&class, &assistant, &student, later).await?;
    let not_enrolled = extend(&class, &teacher, &stranger, later).await?;

    expect(&too_early, StatusCode::UNPROCESSABLE_ENTITY)?;
    assert!(too_early.text.contains("after the batch's due date"));
    expect(&by_assistant, StatusCode::FORBIDDEN)?;
    expect(&not_enrolled, StatusCode::NOT_FOUND)?;
    assert!(not_enrolled.text.contains("not on the class list"));
    Ok(())
}

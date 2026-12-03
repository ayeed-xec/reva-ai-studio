use std::error::Error;

use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::persona::Persona;
use uuid::Uuid;

use crate::support::{
    ASSIGNMENT, Answer, BATCH, CHECKS, Class, LAB, OTHER_ASSIGNMENT, OTHER_BATCH, Person,
    TestResult, class, expect, grader, notebook,
};

const WORK: &str = "model.fit(x, y)\nprint(model.score(x, y))";

async fn two_batches() -> Result<Class, Box<dyn Error>> {
    let class = class(grader).await?;
    class.publish(ASSIGNMENT, BATCH, CHECKS).await?;
    class.publish(OTHER_ASSIGNMENT, OTHER_BATCH, CHECKS).await?;
    Ok(class)
}

async fn get(class: &Class, person: &Person, uri: &str) -> Result<Answer, Box<dyn Error>> {
    class.send(Some(person), Method::GET, uri, None).await
}

async fn listed(class: &Class, person: &Person, uri: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let answer = get(class, person, uri).await?;
    expect(&answer, StatusCode::OK)?;
    let mut ids: Vec<String> = answer.json()?["assignments"]
        .as_array()
        .ok_or("the answer lists no assignments")?
        .iter()
        .filter_map(|assignment| assignment["assignment_id"].as_str().map(str::to_owned))
        .collect();
    ids.sort();
    Ok(ids)
}

async fn submitted(
    class: &Class,
    student: &Person,
    assignment: &str,
) -> Result<String, Box<dyn Error>> {
    let answer = class
        .submit_to(student, assignment, &notebook(WORK, None))
        .await?;
    expect(&answer, StatusCode::ACCEPTED)?;
    class.grade_everything_queued().await?;
    Ok(answer.json()?["id"]
        .as_str()
        .ok_or("the submission answer has no id")?
        .to_owned())
}

fn code(answer: &Answer) -> Result<String, Box<dyn Error>> {
    Ok(answer.json()?["code"]
        .as_str()
        .ok_or("the problem has no code")?
        .to_owned())
}

#[tokio::test]
async fn teacher_sees_only_their_batches_submissions() -> TestResult {
    let class = two_batches().await?;
    let teacher = class.teacher("Asha Rao").await?;
    let other = class.student_of("Meera Iyer", OTHER_BATCH).await?;
    let elsewhere = submitted(&class, &other, OTHER_ASSIGNMENT).await?;

    let assignments = listed(&class, &teacher, "/api/grading/assignments").await?;
    let sheet = get(
        &class,
        &teacher,
        &format!("/api/grading/assignments/{OTHER_ASSIGNMENT}/submissions"),
    )
    .await?;
    let work = get(
        &class,
        &teacher,
        &format!("/api/grading/submissions/{elsewhere}"),
    )
    .await?;
    let release = class
        .send(
            Some(&teacher),
            Method::POST,
            &format!("/api/grading/assignments/{OTHER_ASSIGNMENT}/release"),
            None,
        )
        .await?;

    assert_eq!(assignments, [ASSIGNMENT]);
    expect(&sheet, StatusCode::FORBIDDEN)?;
    assert_eq!(code(&sheet)?, "not_teaching");
    assert!(
        sheet
            .text
            .contains("Ask the AI Lab administrators to add you.")
    );
    expect(&work, StatusCode::FORBIDDEN)?;
    expect(&release, StatusCode::FORBIDDEN)?;
    assert_eq!(code(&release)?, "release_not_allowed");
    Ok(())
}

#[tokio::test]
async fn lab_lead_sees_every_batch_of_their_lab() -> TestResult {
    let class = two_batches().await?;
    let lead = class.person(Persona::Faculty, "Kiran Desai").await?;
    class.assign(&lead, "lab_lead", "lab", LAB).await?;

    let assignments = listed(&class, &lead, "/api/grading/assignments").await?;

    assert_eq!(assignments, [ASSIGNMENT, OTHER_ASSIGNMENT]);
    Ok(())
}

#[tokio::test]
async fn faculty_without_a_batch_or_lab_sees_no_grading() -> TestResult {
    let class = two_batches().await?;
    let faculty = class.person(Persona::Faculty, "Neha Joshi").await?;

    let answer = get(&class, &faculty, "/api/grading/assignments").await?;

    expect(&answer, StatusCode::FORBIDDEN)?;
    Ok(())
}

#[tokio::test]
async fn teaching_assistant_changes_a_score_but_cannot_release() -> TestResult {
    let class = two_batches().await?;
    let assistant = class.person(Persona::Faculty, "Ravi Kumar").await?;
    class
        .assign(&assistant, "teaching_assistant", "batch", OTHER_BATCH)
        .await?;
    let student = class.student_of("Meera Iyer", OTHER_BATCH).await?;
    let work = submitted(&class, &student, OTHER_ASSIGNMENT).await?;

    let changed = class
        .send(
            Some(&assistant),
            Method::POST,
            &format!("/api/grading/submissions/{work}/override"),
            Some(&json!({ "points": 2, "reason": "Accuracy printed in the wrong cell; agreed in lab." })),
        )
        .await?;
    let release = class
        .send(
            Some(&assistant),
            Method::POST,
            &format!("/api/grading/assignments/{OTHER_ASSIGNMENT}/release"),
            None,
        )
        .await?;
    let other_batch = get(
        &class,
        &assistant,
        &format!("/api/grading/assignments/{ASSIGNMENT}/submissions"),
    )
    .await?;
    let seen = get(&class, &assistant, "/api/grading/assignments")
        .await?
        .json()?;

    expect(&changed, StatusCode::OK)?;
    assert_eq!(changed.json()?["points"], 2);
    expect(&release, StatusCode::FORBIDDEN)?;
    assert_eq!(seen["assignments"][0]["can_release"], false);
    assert_eq!(seen["assignments"][0]["can_extend"], false);
    expect(&other_batch, StatusCode::FORBIDDEN)?;
    Ok(())
}

#[tokio::test]
async fn admin_publishes_and_releases_for_any_batch() -> TestResult {
    let class = two_batches().await?;
    let admin = class.person(Persona::Admin, "Lakshmi Menon").await?;
    let student = class.student_of("Meera Iyer", OTHER_BATCH).await?;
    submitted(&class, &student, OTHER_ASSIGNMENT).await?;

    let assignments = listed(&class, &admin, "/api/grading/assignments").await?;
    let release = class
        .send(
            Some(&admin),
            Method::POST,
            &format!("/api/grading/assignments/{OTHER_ASSIGNMENT}/release"),
            None,
        )
        .await?;
    let released = class.released().await?;

    assert_eq!(assignments, [ASSIGNMENT, OTHER_ASSIGNMENT]);
    expect(&release, StatusCode::OK)?;
    assert_eq!(released.assignment, Uuid::parse_str(OTHER_ASSIGNMENT)?);
    assert_eq!(released.batch, Uuid::parse_str(OTHER_BATCH)?);
    assert_eq!(released.released_by.as_uuid(), admin.id);
    Ok(())
}

#[tokio::test]
async fn submitted_counts_are_out_of_the_class_list() -> TestResult {
    let class = class(grader).await?;
    class.publish(ASSIGNMENT, BATCH, CHECKS).await?;
    let teacher = class.teacher("Asha Rao").await?;
    let done = class.student("Aarav Sharma").await?;
    class.student("Meera Iyer").await?;
    class.enrol_without_account("Rohan Verma", "R000")?;
    submitted(&class, &done, ASSIGNMENT).await?;

    let list = get(&class, &teacher, "/api/grading/assignments")
        .await?
        .json()?;
    let sheet = get(
        &class,
        &teacher,
        &format!("/api/grading/assignments/{ASSIGNMENT}/submissions"),
    )
    .await?
    .json()?;

    assert_eq!(list["assignments"][0]["students"], 1);
    assert_eq!(list["assignments"][0]["enrolled"], 3);
    let mut waiting: Vec<&str> = sheet["not_submitted"]
        .as_array()
        .ok_or("the sheet has no not-submitted list")?
        .iter()
        .filter_map(|student| student["display_name"].as_str())
        .collect();
    waiting.sort_unstable();
    assert_eq!(waiting, ["Meera Iyer", "Rohan Verma"]);
    assert_eq!(list["assignments"][0]["can_release"], true);
    assert_eq!(list["assignments"][0]["can_extend"], true);
    let mut accounts: Vec<(&str, bool)> = sheet["not_submitted"]
        .as_array()
        .ok_or("the sheet has no not-submitted list")?
        .iter()
        .map(|student| {
            (
                student["display_name"].as_str().unwrap_or_default(),
                student["student_id"].is_string(),
            )
        })
        .collect();
    accounts.sort_unstable();
    assert_eq!(accounts, [("Meera Iyer", true), ("Rohan Verma", false)]);
    Ok(())
}

#[tokio::test]
async fn students_see_only_their_batches_grades_plus_what_they_submitted() -> TestResult {
    let class = two_batches().await?;
    let student = class.student("Aarav Sharma").await?;
    let moved = class.student("Karthik Nair").await?;
    sqlx::query(
        "INSERT INTO grading_submissions (id, assignment_id, student_id, notebook_key, state, created_at, updated_at)
         VALUES (gen_random_uuid(), $1, $2, 'grading/submissions/earlier/submitted.ipynb', 'queued', now(), now())",
    )
    .bind(Uuid::parse_str(OTHER_ASSIGNMENT)?)
    .bind(moved.id)
    .execute(class.pool())
    .await?;

    let own = listed(&class, &student, "/api/grading/my/assignments").await?;
    let other = get(
        &class,
        &student,
        &format!("/api/grading/my/assignments/{OTHER_ASSIGNMENT}"),
    )
    .await?;
    let submitting = class
        .submit_to(&student, OTHER_ASSIGNMENT, &notebook(WORK, None))
        .await?;
    let kept = listed(&class, &moved, "/api/grading/my/assignments").await?;

    assert_eq!(own, [ASSIGNMENT]);
    expect(&other, StatusCode::NOT_FOUND)?;
    expect(&submitting, StatusCode::NOT_FOUND)?;
    assert_eq!(kept, [ASSIGNMENT, OTHER_ASSIGNMENT]);
    Ok(())
}

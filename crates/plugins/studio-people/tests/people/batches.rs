use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::persona::Persona::{Admin, Faculty, Student};

use crate::support::{Host, TestResult};

#[tokio::test]
async fn a_new_batch_is_listed_with_its_size_and_assigned_faculty() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let faculty = host.sign_in(Faculty, "Priya Nair").await?;
    let batch = host.create_batch(&admin, "  Year 3   Batch 1 ").await?;

    let assigned = host
        .send(
            Some(&admin),
            Method::PUT,
            &format!("/api/people/cohorts/{batch}/faculty/{}", faculty.user_id),
            None,
        )
        .await?;
    let listed = host
        .send(Some(&admin), Method::GET, "/api/people/cohorts", None)
        .await?
        .json()?;

    assert_eq!(assigned.status, StatusCode::NO_CONTENT);
    assert_eq!(
        listed,
        json!({ "cohorts": [{
            "id": batch,
            "name": "Year 3 Batch 1",
            "programme": "CSE AIML",
            "year_of_study": 3,
            "enrolled": 0,
            "faculty": [{ "id": faculty.user_id, "display_name": "Priya Nair" }],
        }] })
    );
    Ok(())
}

#[tokio::test]
async fn assigning_the_same_teacher_twice_keeps_one_assignment() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let faculty = host.sign_in(Faculty, "Priya Nair").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;
    let path = format!("/api/people/cohorts/{batch}/faculty/{}", faculty.user_id);

    host.send(Some(&admin), Method::PUT, &path, None).await?;
    host.send(Some(&admin), Method::PUT, &path, None).await?;
    let roster = host
        .send(
            Some(&admin),
            Method::GET,
            &format!("/api/people/cohorts/{batch}"),
            None,
        )
        .await?
        .json()?;

    assert_eq!(
        roster["cohort"]["faculty"].as_array().map(Vec::len),
        Some(1)
    );
    Ok(())
}

#[tokio::test]
async fn unassigning_a_teacher_removes_them_from_the_batch() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let faculty = host.sign_in(Faculty, "Priya Nair").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;
    let path = format!("/api/people/cohorts/{batch}/faculty/{}", faculty.user_id);
    host.send(Some(&admin), Method::PUT, &path, None).await?;

    let removed = host.send(Some(&admin), Method::DELETE, &path, None).await?;
    let taught = host
        .send(
            Some(&faculty),
            Method::GET,
            "/api/people/teaching/cohorts",
            None,
        )
        .await?
        .json()?;

    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    assert_eq!(taught, json!({ "cohorts": [] }));
    Ok(())
}

#[tokio::test]
async fn only_faculty_can_be_assigned_to_a_batch() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let student = host.sign_in(Student, "Diya Patel").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;

    let answer = host
        .send(
            Some(&admin),
            Method::PUT,
            &format!("/api/people/cohorts/{batch}/faculty/{}", student.user_id),
            None,
        )
        .await?;

    assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        answer.json()?["message"],
        "Diya Patel is not a faculty member, so cannot be assigned to a batch."
    );
    Ok(())
}

#[tokio::test]
async fn the_faculty_picker_lists_only_faculty() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let faculty = host.sign_in(Faculty, "Priya Nair").await?;
    host.sign_in(Student, "Diya Patel").await?;

    let listed = host
        .send(Some(&admin), Method::GET, "/api/people/faculty", None)
        .await?
        .json()?;

    assert_eq!(
        listed,
        json!({ "faculty": [{ "id": faculty.user_id, "display_name": "Priya Nair" }] })
    );
    Ok(())
}

#[tokio::test]
async fn a_second_batch_with_the_same_name_is_refused() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    host.create_batch(&admin, "Year 3 Batch 1").await?;

    let answer = host
        .send(
            Some(&admin),
            Method::POST,
            "/api/people/cohorts",
            Some(&json!({ "name": "Year 3 Batch 1", "programme": "CSE AIDS", "year_of_study": 3 })),
        )
        .await?;

    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(
        answer.json()?["message"],
        "A batch named Year 3 Batch 1 already exists. Choose another name."
    );
    Ok(())
}

#[tokio::test]
async fn a_batch_with_an_impossible_year_is_refused() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;

    let answer = host
        .send(
            Some(&admin),
            Method::POST,
            "/api/people/cohorts",
            Some(&json!({ "name": "Year 9 Batch 1", "programme": "CSE AIML", "year_of_study": 9 })),
        )
        .await?;

    assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(answer.json()?["code"], "invalid_cohort");
    Ok(())
}

#[tokio::test]
async fn a_batch_that_does_not_exist_is_reported_as_missing() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;

    let answer = host
        .send(
            Some(&admin),
            Method::GET,
            "/api/people/cohorts/0190d1a0-0000-7000-8000-000000000000",
            None,
        )
        .await?;

    assert_eq!(answer.status, StatusCode::NOT_FOUND);
    assert_eq!(answer.json()?["code"], "cohort_not_found");
    Ok(())
}

#[tokio::test]
async fn the_users_list_names_the_batches_a_teacher_is_assigned_to() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let faculty = host.sign_in(Faculty, "Priya Nair").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;
    host.send(
        Some(&admin),
        Method::PUT,
        &format!("/api/people/cohorts/{batch}/faculty/{}", faculty.user_id),
        None,
    )
    .await?;

    let users = host
        .send(Some(&admin), Method::GET, "/api/people/users", None)
        .await?
        .json()?;

    let cohorts: Vec<(&str, &serde_json::Value)> = users["users"]
        .as_array()
        .ok_or("no users array")?
        .iter()
        .map(|user| {
            (
                user["display_name"].as_str().unwrap_or_default(),
                &user["cohorts"],
            )
        })
        .collect();
    assert_eq!(
        cohorts,
        [
            ("Fixture Admin", &json!([])),
            ("Priya Nair", &json!(["Year 3 Batch 1"])),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn the_roles_list_shows_what_each_persona_may_do_in_people() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;

    let roles = host
        .send(Some(&admin), Method::GET, "/api/people/roles", None)
        .await?
        .json()?;

    let holders = |permission: &str| -> Vec<String> {
        roles["roles"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|role| {
                role["permissions"]
                    .as_array()
                    .is_some_and(|granted| granted.contains(&json!(permission)))
            })
            .map(|role| role["persona"].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    assert_eq!(holders("people.manage_cohorts"), ["admin"]);
    assert_eq!(holders("people.view_own_cohorts"), ["faculty"]);
    Ok(())
}

use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::persona::Persona::{Admin, Faculty, Student};
use studio_people::ClassLists;
use studio_ports::roster::{PersonId, Roster};

use crate::support::{Host, Session, TestResult, roster};

async fn assign(host: &Host, admin: &Session, batch: &str, faculty: &Session) -> TestResult {
    let answer = host
        .send(
            Some(admin),
            Method::PUT,
            &format!("/api/people/cohorts/{batch}/faculty/{}", faculty.user_id),
            None,
        )
        .await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT, "{}", answer.text);
    Ok(())
}

#[tokio::test]
async fn a_faculty_member_sees_only_the_batches_assigned_to_them() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let priya = host.sign_in(Faculty, "Priya Nair").await?;
    let ravi = host.sign_in(Faculty, "Ravi Kumar").await?;
    let first = host.create_batch(&admin, "Year 3 Batch 1").await?;
    let second = host.create_batch(&admin, "Year 3 Batch 2").await?;
    let third = host.create_batch(&admin, "Year 2 Batch 4").await?;
    assign(&host, &admin, &first, &priya).await?;
    assign(&host, &admin, &third, &priya).await?;
    assign(&host, &admin, &second, &ravi).await?;

    let taught = host
        .send(
            Some(&priya),
            Method::GET,
            "/api/people/teaching/cohorts",
            None,
        )
        .await?
        .json()?;

    let names: Vec<&str> = taught["cohorts"]
        .as_array()
        .ok_or("no cohorts array")?
        .iter()
        .filter_map(|cohort| cohort["name"].as_str())
        .collect();
    assert_eq!(names, ["Year 2 Batch 4", "Year 3 Batch 1"]);
    Ok(())
}

#[tokio::test]
async fn a_faculty_member_reads_the_roster_of_their_own_batch() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let priya = host.sign_in(Faculty, "Priya Nair").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;
    assign(&host, &admin, &batch, &priya).await?;
    host.send(
        Some(&admin),
        Method::POST,
        &format!("/api/people/cohorts/{batch}/roster"),
        Some(&roster(&[(
            "R23CS0101",
            "Diya Patel",
            "diya.patel@example.edu",
        )])),
    )
    .await?;

    let answer = host
        .send(
            Some(&priya),
            Method::GET,
            &format!("/api/people/teaching/cohorts/{batch}"),
            None,
        )
        .await?;

    assert_eq!(answer.status, StatusCode::OK);
    let view = answer.json()?;
    assert_eq!(view["cohort"]["name"], "Year 3 Batch 1");
    assert_eq!(
        view["enrolments"],
        json!([{ "roll_number": "R23CS0101", "display_name": "Diya Patel", "email": "diya.patel@example.edu" }])
    );
    Ok(())
}

#[tokio::test]
async fn a_faculty_member_cannot_read_another_teachers_batch() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let priya = host.sign_in(Faculty, "Priya Nair").await?;
    let ravi = host.sign_in(Faculty, "Ravi Kumar").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 2").await?;
    assign(&host, &admin, &batch, &ravi).await?;

    let answer = host
        .send(
            Some(&priya),
            Method::GET,
            &format!("/api/people/teaching/cohorts/{batch}"),
            None,
        )
        .await?;

    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    assert_eq!(
        answer.json()?["message"],
        "You do not teach Year 3 Batch 2. Ask the AI Lab administrators to add you."
    );
    Ok(())
}

#[tokio::test]
async fn removing_a_student_takes_them_off_the_class_list_and_adding_them_again_restores_it()
-> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let priya = host.sign_in(Faculty, "Priya Nair").await?;
    let ravi = host.sign_in(Faculty, "Ravi Kumar").await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;
    assign(&host, &admin, &batch, &priya).await?;
    let diya = host.sign_in(Student, "Diya Patel").await?;
    let person = PersonId::from_uuid(diya.user_id);
    sqlx::query("UPDATE users SET email = 'diya.patel@example.edu' WHERE id = $1")
        .bind(diya.user_id)
        .execute(host.pool())
        .await?;
    let class = roster(&[("R23CS0101", "Diya Patel", "diya.patel@example.edu")]);
    let import = format!("/api/people/teaching/cohorts/{batch}/roster");
    let student = format!("/api/people/teaching/cohorts/{batch}/students/R23CS0101");
    let lists = ClassLists::new(host.pool().clone());
    host.send(Some(&priya), Method::POST, &import, Some(&class))
        .await?;
    let before = lists.batches_of(person).await?;

    assert_eq!(before.len(), 1);
    let refused = host
        .send(Some(&ravi), Method::DELETE, &student, None)
        .await?;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
    let removed = host
        .send(Some(&priya), Method::DELETE, &student, None)
        .await?;
    assert_eq!(removed.status, StatusCode::NO_CONTENT, "{}", removed.text);
    let after = lists.batches_of(person).await?;
    let again = host
        .send(Some(&priya), Method::DELETE, &student, None)
        .await?;
    let accounts: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE id = $1")
        .bind(person.as_uuid())
        .fetch_one(host.pool())
        .await?;
    let (actor, target, detail): (uuid::Uuid, uuid::Uuid, String) = sqlx::query_as(
        "SELECT e.actor_id, d.target_user, d.detail FROM audit_events e
         JOIN audit_details d ON d.audit_id = e.id WHERE e.method = 'STUDENT_REMOVED'",
    )
    .fetch_one(host.pool())
    .await?;
    host.send(Some(&priya), Method::POST, &import, Some(&class))
        .await?;
    let restored = lists.batches_of(person).await?;

    assert_eq!(after.len(), 0);
    assert_eq!(again.status, StatusCode::NOT_FOUND);
    assert_eq!(again.json()?["code"], "student_not_on_class_list");
    assert_eq!(accounts, 1);
    assert_eq!(actor, priya.user_id);
    assert_eq!(target, person.as_uuid());
    assert!(detail.contains("Year 3 Batch 1"), "{detail}");
    assert_eq!(restored, before);
    Ok(())
}

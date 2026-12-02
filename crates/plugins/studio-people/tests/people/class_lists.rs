use axum::http::Method;
use studio_auth::persona::Persona::{Admin, Student};
use studio_people::ClassLists;
use studio_ports::roster::{BatchId, PersonId, Roster, RosterEntry};
use uuid::Uuid;

use crate::support::{Host, TestResult, roster};

fn batch_id(id: &str) -> Result<BatchId, uuid::Error> {
    Ok(BatchId::from_uuid(Uuid::parse_str(id)?))
}

#[tokio::test]
async fn a_student_is_found_in_every_batch_that_lists_their_email() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let diya = host.sign_in(Student, "Diya Patel").await?;
    sqlx::query("UPDATE users SET email = 'Diya.Patel@Example.edu' WHERE id = $1")
        .bind(diya.user_id)
        .execute(host.pool())
        .await?;
    let core = host.create_batch(&admin, "Year 3 Batch 1").await?;
    let elective = host.create_batch(&admin, "Elective: Speech AI").await?;
    let other = host.create_batch(&admin, "Year 3 Batch 2").await?;
    let list = roster(&[
        ("R23CS0101", "Diya Patel", "diya.patel@example.edu"),
        ("R23CS0102", "Arjun Menon", "arjun.menon@example.edu"),
    ]);
    for batch in [&core, &elective] {
        host.send(
            Some(&admin),
            Method::POST,
            &format!("/api/people/cohorts/{batch}/roster"),
            Some(&list),
        )
        .await?;
    }
    let class_lists = ClassLists::new(host.pool().clone());

    let batches = class_lists
        .batches_of(PersonId::from_uuid(diya.user_id))
        .await?;
    let students = class_lists.students_of(batch_id(&core)?).await?;

    assert_eq!(batches, [batch_id(&core)?, batch_id(&elective)?]);
    assert_eq!(
        students,
        [
            RosterEntry {
                roll_number: "R23CS0101".to_owned(),
                display_name: "Diya Patel".to_owned(),
                email: "diya.patel@example.edu".to_owned(),
                person: Some(PersonId::from_uuid(diya.user_id)),
            },
            RosterEntry {
                roll_number: "R23CS0102".to_owned(),
                display_name: "Arjun Menon".to_owned(),
                email: "arjun.menon@example.edu".to_owned(),
                person: None,
            },
        ]
    );
    assert_eq!(class_lists.students_of(batch_id(&other)?).await?, []);
    Ok(())
}

#[tokio::test]
async fn a_person_on_no_class_list_is_in_no_batch() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;

    let batches = ClassLists::new(host.pool().clone())
        .batches_of(PersonId::from_uuid(admin.user_id))
        .await?;

    assert_eq!(batches, []);
    Ok(())
}

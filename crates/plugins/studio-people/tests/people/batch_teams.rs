use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona::{Admin, Faculty, Student};
use studio_plugin::Clock;
use time::Duration;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::support::{Answer, Host, Session, TestResult, roster};

async fn give(
    host: &Host,
    admin: &Session,
    batch: &str,
    person: &Session,
    body: &Value,
) -> TestResult {
    let answer = host
        .send(
            Some(admin),
            Method::PUT,
            &format!("/api/people/cohorts/{batch}/faculty/{}", person.user_id),
            Some(body),
        )
        .await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT, "{}", answer.text);
    Ok(())
}

const TEACHING: &str = "/api/people/teaching/cohorts";
const ADMIN: &str = "/api/people/cohorts";

async fn import(
    host: &Host,
    session: &Session,
    batch: &str,
    preview: bool,
) -> Result<Answer, Box<dyn std::error::Error>> {
    let path = if preview {
        format!("{batch}/roster/preview")
    } else {
        format!("{batch}/roster")
    };
    host.send(
        Some(session),
        Method::POST,
        &path,
        Some(&roster(&[(
            "R23CS0101",
            "Diya Patel",
            "diya.patel@example.edu",
        )])),
    )
    .await
}

fn names(list: &Value) -> Vec<String> {
    list["cohorts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|cohort| cohort["name"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn teacher_sees_and_imports_only_their_own_batch() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let asha = host.sign_in(Faculty, "Asha Rao").await?;
    let first = host.create_batch(&admin, "Year 3 Batch 1").await?;
    let third = host.create_batch(&admin, "Batch 3").await?;
    give(&host, &admin, &first, &asha, &json!({ "role": "teacher" })).await?;

    let previewed = import(&host, &asha, &format!("{TEACHING}/{first}"), true).await?;
    let imported = import(&host, &asha, &format!("{TEACHING}/{first}"), false).await?;
    let mine = host
        .send(
            Some(&asha),
            Method::GET,
            "/api/people/teaching/cohorts",
            None,
        )
        .await?
        .json()?;
    let refused_read = host
        .send(
            Some(&asha),
            Method::GET,
            &format!("{TEACHING}/{third}"),
            None,
        )
        .await?;
    let refused_import = import(&host, &asha, &format!("{TEACHING}/{third}"), false).await?;

    assert_eq!(previewed.status, StatusCode::OK, "{}", previewed.text);
    assert_eq!(previewed.json()?["added"], 1);
    assert_eq!(imported.status, StatusCode::OK, "{}", imported.text);
    assert_eq!(names(&mine), ["Year 3 Batch 1"]);
    assert_eq!(mine["cohorts"][0]["enrolled"], 1);
    for refused in [refused_read, refused_import] {
        assert_eq!(refused.status, StatusCode::FORBIDDEN);
        assert_eq!(
            refused.json()?["message"],
            "You do not teach Batch 3. Ask the AI Lab administrators to add you."
        );
    }
    Ok(())
}

#[tokio::test]
async fn teaching_assistant_sees_the_roster_but_cannot_import_it() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let asha = host.sign_in(Faculty, "Asha Rao").await?;
    let kiran = host.sign_in(Student, "Kiran Shetty").await?;
    let first = host.create_batch(&admin, "Batch 1").await?;
    let second = host.create_batch(&admin, "Batch 2").await?;
    give(&host, &admin, &first, &asha, &json!({})).await?;
    give(
        &host,
        &admin,
        &second,
        &asha,
        &json!({ "role": "teaching_assistant" }),
    )
    .await?;
    give(
        &host,
        &admin,
        &second,
        &kiran,
        &json!({ "role": "teaching_assistant" }),
    )
    .await?;
    import(&host, &admin, &format!("{ADMIN}/{second}"), false).await?;

    let kirans = host
        .send(
            Some(&kiran),
            Method::GET,
            "/api/people/teaching/cohorts",
            None,
        )
        .await?
        .json()?;
    let read = host
        .send(
            Some(&kiran),
            Method::GET,
            &format!("{TEACHING}/{second}"),
            None,
        )
        .await?;
    let kiran_import = import(&host, &kiran, &format!("{TEACHING}/{second}"), true).await?;
    let asha_import = import(&host, &asha, &format!("{TEACHING}/{second}"), false).await?;

    assert_eq!(names(&kirans), ["Batch 2"]);
    assert_eq!(read.status, StatusCode::OK, "{}", read.text);
    assert_eq!(read.json()?["enrolments"].as_array().map(Vec::len), Some(1));
    for refused in [kiran_import, asha_import] {
        assert_eq!(refused.status, StatusCode::FORBIDDEN);
        assert_eq!(
            refused.json()?["message"],
            "You can see the class list of Batch 2 but not change it. Ask a teacher of Batch 2 or the AI Lab administrators to import it."
        );
    }
    Ok(())
}

#[tokio::test]
async fn several_teachers_and_a_teaching_assistant_share_one_batch() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let asha = host.sign_in(Faculty, "Asha Rao").await?;
    let ravi = host.sign_in(Faculty, "Ravi Kumar").await?;
    let kiran = host.sign_in(Student, "Kiran Shetty").await?;
    let batch = host.create_batch(&admin, "Batch 3").await?;
    give(&host, &admin, &batch, &asha, &json!({})).await?;
    give(&host, &admin, &batch, &ravi, &json!({ "role": "teacher" })).await?;
    give(
        &host,
        &admin,
        &batch,
        &kiran,
        &json!({ "role": "teaching_assistant" }),
    )
    .await?;

    let by_ravi = import(&host, &ravi, &format!("{TEACHING}/{batch}"), false).await?;
    let batch_view = host
        .send(
            Some(&asha),
            Method::GET,
            &format!("{TEACHING}/{batch}"),
            None,
        )
        .await?
        .json()?;

    assert_eq!(by_ravi.status, StatusCode::OK, "{}", by_ravi.text);
    assert_eq!(
        batch_view["cohort"]["faculty"],
        json!([
            { "id": asha.user_id, "display_name": "Asha Rao", "role": "teacher", "until": null },
            { "id": ravi.user_id, "display_name": "Ravi Kumar", "role": "teacher", "until": null },
            { "id": kiran.user_id, "display_name": "Kiran Shetty", "role": "teaching_assistant", "until": null },
        ])
    );
    assert_eq!(batch_view["enrolments"].as_array().map(Vec::len), Some(1));
    Ok(())
}

#[tokio::test]
async fn substitute_teacher_leaves_the_batch_at_their_end_date() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let ravi = host.sign_in(Faculty, "Ravi Kumar").await?;
    let batch = host.create_batch(&admin, "Batch 3").await?;
    let until = (host.clock.now() + Duration::hours(1)).format(&Rfc3339)?;
    give(
        &host,
        &admin,
        &batch,
        &ravi,
        &json!({ "role": "teacher", "until": until }),
    )
    .await?;
    let path = format!("{ADMIN}/{batch}");

    let during = host
        .send(Some(&admin), Method::GET, &path, None)
        .await?
        .json()?;
    host.clock.advance(Duration::hours(2));
    let after = host
        .send(Some(&admin), Method::GET, &path, None)
        .await?
        .json()?;

    assert_eq!(
        during["cohort"]["faculty"],
        json!([{ "id": ravi.user_id, "display_name": "Ravi Kumar", "role": "teacher", "until": until }])
    );
    assert_eq!(after["cohort"]["faculty"], json!([]));
    Ok(())
}

#[tokio::test]
async fn removing_a_person_from_a_batch_ends_both_of_their_roles_there() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let asha = host.sign_in(Faculty, "Asha Rao").await?;
    let batch = host.create_batch(&admin, "Batch 3").await?;
    give(&host, &admin, &batch, &asha, &json!({})).await?;
    give(
        &host,
        &admin,
        &batch,
        &asha,
        &json!({ "role": "teaching_assistant" }),
    )
    .await?;

    let removed = host
        .send(
            Some(&admin),
            Method::DELETE,
            &format!("/api/people/cohorts/{batch}/faculty/{}", asha.user_id),
            None,
        )
        .await?;
    let mine = host
        .send(
            Some(&asha),
            Method::GET,
            "/api/people/teaching/cohorts",
            None,
        )
        .await?
        .json()?;

    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    assert_eq!(mine, json!({ "cohorts": [] }));
    Ok(())
}

#[tokio::test]
async fn no_one_is_added_to_a_batch_that_does_not_exist() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let asha = host.sign_in(Faculty, "Asha Rao").await?;

    let answer = host
        .send(
            Some(&admin),
            Method::PUT,
            &format!(
                "/api/people/cohorts/0190d1a0-0000-7000-8000-000000000000/faculty/{}",
                asha.user_id
            ),
            None,
        )
        .await?;

    assert_eq!(answer.status, StatusCode::NOT_FOUND);
    assert_eq!(answer.json()?["code"], "cohort_not_found");
    Ok(())
}

#[tokio::test]
async fn an_elective_batch_needs_no_programme() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;

    let created = host
        .send(
            Some(&admin),
            Method::POST,
            "/api/people/cohorts",
            Some(&json!({ "name": "Elective: Speech AI", "year_of_study": 3 })),
        )
        .await?;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    assert_eq!(created.json()?["programme"], Value::Null);
    Ok(())
}

async fn hold_mentor_role(pool: &sqlx::PgPool, person: Uuid) -> TestResult {
    let role = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO roles (id, key, name, description, scope) VALUES ($1, 'mtech_mentor', 'M.Tech mentor', 'Mentors M.Tech students.', 'global')",
    )
    .bind(role)
    .execute(pool)
    .await?;
    sqlx::query("INSERT INTO role_permissions (role_id, permission) VALUES ($1, 'people.teach')")
        .bind(role)
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO role_assignments (id, user_id, role_id, scope, source) VALUES ($1, $2, $3, 'global', 'admin')",
    )
    .bind(Uuid::now_v7())
    .bind(person)
    .bind(role)
    .execute(pool)
    .await?;
    Ok(())
}

#[tokio::test]
async fn a_custom_role_that_may_teach_joins_a_batch_team_and_the_mentor_list() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let meera = host.sign_in(Student, "Meera Iyer").await?;
    let diya = host.sign_in(Student, "Diya Patel").await?;
    let batch = host.create_batch(&admin, "M.Tech Batch 1").await?;
    hold_mentor_role(host.pool(), meera.user_id).await?;

    give(&host, &admin, &batch, &meera, &json!({ "role": "teacher" })).await?;
    let refused = host
        .send(
            Some(&admin),
            Method::PUT,
            &format!("/api/people/cohorts/{batch}/faculty/{}", diya.user_id),
            Some(&json!({ "role": "teacher" })),
        )
        .await?;
    let mentors = host
        .send(Some(&admin), Method::GET, "/api/people/faculty", None)
        .await?;

    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.json()?["code"], "not_faculty");
    assert!(mentors.text.contains("Meera Iyer"), "{}", mentors.text);
    assert!(!mentors.text.contains("Diya Patel"), "{}", mentors.text);
    Ok(())
}

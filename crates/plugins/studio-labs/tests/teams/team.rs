use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::persona::Persona;
use uuid::Uuid;

use crate::support::{Host, TestResult, titles};

#[tokio::test]
async fn a_faculty_member_creates_a_lab_and_becomes_its_lead() -> TestResult {
    let host = Host::start().await?;
    let asha = host.sign_in(Persona::Faculty, "Asha Rao").await?;
    let ravi = host.sign_in(Persona::Faculty, "Ravi Kumar").await?;

    let lab = host.create_lab(&asha, "G21").await?;
    host.create_lab(&ravi, "G22").await?;
    let hers = host.send(&asha, Method::GET, "/labs", None).await?;
    let his = host.send(&ravi, Method::GET, "/labs", None).await?;
    let opened = host
        .send(&ravi, Method::GET, &format!("/labs/{lab}"), None)
        .await?;

    assert_eq!(titles(&hers, "labs", "slug"), ["G21"]);
    assert_eq!(
        hers.body["labs"][0]["team"],
        json!([{ "id": asha.id, "display_name": "Asha Rao", "role": "lead", "until": null }])
    );
    assert_eq!(titles(&his, "labs", "slug"), ["G22"]);
    assert_eq!(opened.status, StatusCode::NOT_FOUND);
    assert_eq!(opened.body["code"], "lab_not_found");
    Ok(())
}

#[tokio::test]
async fn admin_creates_a_lab_and_assigns_a_lead_and_teachers() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Persona::Admin, "Lab Admin").await?;
    let asha = host.sign_in(Persona::Faculty, "Asha Rao").await?;
    let ravi = host.sign_in(Persona::Faculty, "Ravi Kumar").await?;
    let meena = host.sign_in(Persona::Faculty, "Meena Iyer").await?;
    let lab = host.create_lab(&admin, "G21").await?;
    let before = host
        .send(&admin, Method::GET, &format!("/labs/{lab}"), None)
        .await?;

    for (person, role) in [(&ravi, "teacher"), (&asha, "lead"), (&meena, "teacher")] {
        let added = host.add_to_team(&admin, &lab, person, role).await?;
        assert_eq!(added.status, StatusCode::NO_CONTENT, "{}", added.body);
    }
    let after = host
        .send(&admin, Method::GET, &format!("/labs/{lab}"), None)
        .await?;
    let ravis_labs = host.send(&ravi, Method::GET, "/labs", None).await?;

    assert_eq!(before.body["team"], json!([]));
    assert_eq!(
        titles(&after, "team", "display_name"),
        ["Asha Rao", "Meena Iyer", "Ravi Kumar"]
    );
    assert_eq!(
        titles(&after, "team", "role"),
        ["lead", "teacher", "teacher"]
    );
    assert_eq!(titles(&ravis_labs, "labs", "slug"), ["G21"]);
    let recorded: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM role_changes WHERE action = 'assigned' AND actor_id = $1 AND scope = 'lab' AND scope_id = $2::uuid",
    )
    .bind(admin.id)
    .bind(&lab)
    .fetch_one(host.pool())
    .await?;
    assert_eq!(recorded, 3);
    Ok(())
}

#[tokio::test]
async fn lab_teacher_cannot_edit_lab_content() -> TestResult {
    let host = Host::start().await?;
    let asha = host.sign_in(Persona::Faculty, "Asha Rao").await?;
    let ravi = host.sign_in(Persona::Faculty, "Ravi Kumar").await?;
    let lab = host.create_lab(&asha, "G21").await?;
    host.add_to_team(&asha, &lab, &ravi, "teacher").await?;

    let seen = host
        .send(&ravi, Method::GET, &format!("/labs/{lab}"), None)
        .await?;
    let replaced = host
        .upload(
            &ravi,
            &format!("/labs/{lab}/versions/1/files/notebook.ipynb"),
            b"changed by a teacher",
        )
        .await?;
    let new_version = host
        .send(&ravi, Method::POST, &format!("/labs/{lab}/versions"), None)
        .await?;

    assert_eq!(seen.status, StatusCode::OK, "{}", seen.body);
    for refused in [&replaced, &new_version] {
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
        assert_eq!(refused.body["code"], "not_lab_lead");
    }
    assert_eq!(
        replaced.text("message"),
        "Only this lab's lead can change its files and settings. Ask the lead to make the change, or to make you a lead."
    );
    Ok(())
}

#[tokio::test]
async fn a_lead_adds_a_teacher_but_a_teacher_cannot_change_the_team() -> TestResult {
    let host = Host::start().await?;
    let asha = host.sign_in(Persona::Faculty, "Asha Rao").await?;
    let ravi = host.sign_in(Persona::Faculty, "Ravi Kumar").await?;
    let meena = host.sign_in(Persona::Faculty, "Meena Iyer").await?;
    let lab = host.create_lab(&asha, "G21").await?;

    let by_lead = host.add_to_team(&asha, &lab, &ravi, "teacher").await?;
    let by_teacher = host.add_to_team(&ravi, &lab, &meena, "teacher").await?;
    let by_outsider = host.add_to_team(&meena, &lab, &meena, "lead").await?;

    assert_eq!(by_lead.status, StatusCode::NO_CONTENT, "{}", by_lead.body);
    assert_eq!(
        by_teacher.status,
        StatusCode::FORBIDDEN,
        "{}",
        by_teacher.body
    );
    assert_eq!(by_teacher.body["code"], "team_locked");
    assert_eq!(by_outsider.status, StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn only_faculty_can_join_a_lab_team() -> TestResult {
    let host = Host::start().await?;
    let asha = host.sign_in(Persona::Faculty, "Asha Rao").await?;
    let diya = host.sign_in(Persona::Student, "Diya Patel").await?;
    let lab = host.create_lab(&asha, "G21").await?;

    let student = host.add_to_team(&asha, &lab, &diya, "teacher").await?;
    let nobody = host
        .send(
            &asha,
            Method::PUT,
            &format!("/labs/{lab}/team/{}", Uuid::now_v7()),
            None,
        )
        .await?;

    assert_eq!(student.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(student.body["code"], "not_faculty");
    assert_eq!(nobody.status, StatusCode::NOT_FOUND);
    assert_eq!(nobody.body["code"], "person_not_found");
    Ok(())
}

#[tokio::test]
async fn last_lead_of_a_published_lab_cannot_be_removed() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Persona::Admin, "Lab Admin").await?;
    let asha = host.sign_in(Persona::Faculty, "Asha Rao").await?;
    let ravi = host.sign_in(Persona::Faculty, "Ravi Kumar").await?;
    let batch = Uuid::now_v7();
    let lab = host.create_lab(&asha, "G21").await?;
    host.teach_batch(&admin, &asha, batch).await?;
    let published = host.publish(&asha, (&lab, 1), batch, 0).await?;
    assert_eq!(published.status, StatusCode::CREATED, "{}", published.body);
    let removal = format!("/labs/{lab}/team/{}", asha.id);

    let removed = host.send(&admin, Method::DELETE, &removal, None).await?;
    let demoted = host.add_to_team(&admin, &lab, &asha, "teacher").await?;
    host.add_to_team(&admin, &lab, &ravi, "lead").await?;
    let handed_over = host.send(&admin, Method::DELETE, &removal, None).await?;
    let team = host
        .send(&admin, Method::GET, &format!("/labs/{lab}"), None)
        .await?;

    for refused in [&removed, &demoted] {
        assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
        assert_eq!(refused.body["code"], "last_lead");
    }
    assert_eq!(
        removed.text("message"),
        "Choose a new lead first. This lab is published, so it must keep at least one lead."
    );
    assert_eq!(
        handed_over.status,
        StatusCode::NO_CONTENT,
        "{}",
        handed_over.body
    );
    assert_eq!(titles(&team, "team", "display_name"), ["Ravi Kumar"]);
    Ok(())
}

#[tokio::test]
async fn a_teacher_becomes_a_lead_with_one_role_on_the_lab() -> TestResult {
    let host = Host::start().await?;
    let asha = host.sign_in(Persona::Faculty, "Asha Rao").await?;
    let ravi = host.sign_in(Persona::Faculty, "Ravi Kumar").await?;
    let lab = host.create_lab(&asha, "G21").await?;
    host.add_to_team(&asha, &lab, &ravi, "teacher").await?;

    let promoted = host.add_to_team(&asha, &lab, &ravi, "lead").await?;
    let again = host.add_to_team(&asha, &lab, &ravi, "lead").await?;
    let edited = host
        .upload(
            &ravi,
            &format!("/labs/{lab}/versions/1/files/notebook.ipynb"),
            b"edited by the new lead",
        )
        .await?;
    let team = host
        .send(&asha, Method::GET, &format!("/labs/{lab}"), None)
        .await?;

    assert_eq!(promoted.status, StatusCode::NO_CONTENT, "{}", promoted.body);
    assert_eq!(again.status, StatusCode::NO_CONTENT);
    assert_eq!(edited.status, StatusCode::NO_CONTENT, "{}", edited.body);
    assert_eq!(titles(&team, "team", "role"), ["lead", "lead"]);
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
async fn a_custom_role_that_may_teach_joins_a_lab_team() -> TestResult {
    let host = Host::start().await?;
    let asha = host.sign_in(Persona::Faculty, "Asha Rao").await?;
    let meera = host.sign_in(Persona::Student, "Meera Iyer").await?;
    let diya = host.sign_in(Persona::Student, "Diya Patel").await?;
    let lab = host.create_lab(&asha, "G22").await?;
    hold_mentor_role(host.pool(), meera.id).await?;

    let mentor = host.add_to_team(&asha, &lab, &meera, "teacher").await?;
    let student = host.add_to_team(&asha, &lab, &diya, "teacher").await?;

    assert!(mentor.status.is_success(), "{}", mentor.body);
    assert_eq!(student.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(student.body["code"], "not_faculty");
    Ok(())
}

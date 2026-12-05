use std::error::Error;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_clusterops::{HIGH_RISK, READ, WRITE};
use studio_plugin::{Caller, Permission, UserId};
use uuid::Uuid;

use crate::access::rancher;
use crate::cluster::Seen;
use crate::cluster_access::studio_person;
use crate::support::{Studio, TestResult, holding};

fn manager(user: Uuid, high_risk: bool) -> Caller {
    let mut permissions = vec![READ, WRITE, Permission::ROLES_MANAGE];
    if high_risk {
        permissions.push(HIGH_RISK);
    }
    holding(UserId::from_uuid(user), &permissions)
}

async fn role_id(studio: &Studio, key: &str) -> Result<Uuid, Box<dyn Error>> {
    Ok(sqlx::query_scalar("SELECT id FROM roles WHERE key = $1")
        .bind(key)
        .fetch_one(studio.db.db().pool())
        .await?)
}

async fn held(studio: &Studio, person: Uuid) -> Result<Vec<String>, Box<dyn Error>> {
    Ok(sqlx::query_scalar(
        "SELECT roles.key FROM role_assignments JOIN roles ON roles.id = role_assignments.role_id
         WHERE role_assignments.user_id = $1 ORDER BY roles.key",
    )
    .bind(person)
    .fetch_all(studio.db.db().pool())
    .await?)
}

async fn change_role(
    studio: &Studio,
    caller: &Caller,
    person: Uuid,
    key: &str,
) -> Result<(StatusCode, Value), Box<dyn Error>> {
    let role = role_id(studio, key).await?;
    studio
        .send(
            false,
            caller,
            Method::PUT,
            &format!("/access/accounts/{person}/role"),
            Some(json!({ "role": role })),
        )
        .await
}

async fn sign_in(
    studio: &Studio,
    caller: &Caller,
    person: Uuid,
    disabled: bool,
) -> Result<(StatusCode, Value), Box<dyn Error>> {
    studio
        .send(
            false,
            caller,
            Method::PUT,
            &format!("/access/accounts/{person}/sign-in"),
            Some(json!({ "disabled": disabled })),
        )
        .await
}

async fn disabled(studio: &Studio, person: Uuid) -> Result<bool, Box<dyn Error>> {
    Ok(
        sqlx::query_scalar("SELECT disabled_at IS NOT NULL FROM users WHERE id = $1")
            .bind(person)
            .fetch_one(studio.db.db().pool())
            .await?,
    )
}

fn bound(writes: &[Seen]) -> Vec<String> {
    writes
        .iter()
        .filter(|seen| seen.method == Method::POST)
        .map(|seen| {
            seen.body["roleTemplateId"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        })
        .collect()
}

fn script_binding_writes(studio: &Studio) {
    studio.cluster.answer_rancher(
        Method::POST,
        "/projectroletemplatebindings",
        StatusCode::CREATED,
        json!({ "id": "p-inf:prtb-9", "projectId": "local:p-inf", "roleTemplateId": "x" }),
    );
    studio.cluster.answer_rancher(
        Method::DELETE,
        "/projectroletemplatebindings/p-inf:prtb-1",
        StatusCode::NO_CONTENT,
        json!(null),
    );
}

#[tokio::test]
async fn a_role_change_swaps_the_studio_role_and_leaves_rancher_alone_when_cluster_access_is_off()
-> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    let admin = studio_person(&studio, "Lakshmi Anand", None, "admin").await?;
    let meera = studio_person(&studio, "Meera Iyer", Some("meera@reva.example"), "faculty").await?;

    let (status, body) = change_role(&studio, &manager(admin, false), meera, "researcher").await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["cluster"], "not_on");
    assert_eq!(held(&studio, meera).await?, ["researcher"]);
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn a_role_change_for_someone_with_cluster_access_moves_their_rancher_roles() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    script_binding_writes(&studio);
    let admin = studio_person(&studio, "Lakshmi Anand", None, "admin").await?;
    let asha = studio_person(&studio, "Asha Rao", Some("asha@reva.example"), "student").await?;

    let (status, body) = change_role(&studio, &manager(admin, false), asha, "researcher").await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["cluster"], "updated");
    assert_eq!(held(&studio, asha).await?, ["researcher"]);
    let writes = studio.cluster.writes();
    assert_eq!(
        bound(&writes),
        ["inference-researcher", "finetune-researcher"]
    );
    assert_eq!(writes.len(), 3);
    assert_eq!(writes[2].method, Method::DELETE);
    assert_eq!(
        writes[2].path,
        "/v3/projectroletemplatebindings/p-inf:prtb-1"
    );
    assert_eq!(studio.recorded().await?[0].0, "set_project_roles");
    Ok(())
}

#[tokio::test]
async fn faculty_gets_the_researcher_inference_role_only() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    script_binding_writes(&studio);
    let admin = studio_person(&studio, "Lakshmi Anand", None, "admin").await?;
    let asha = studio_person(&studio, "Asha Rao", Some("asha@reva.example"), "student").await?;

    let (status, body) = change_role(&studio, &manager(admin, false), asha, "faculty").await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(bound(&studio.cluster.writes()), ["inference-researcher"]);
    Ok(())
}

#[tokio::test]
async fn a_cluster_failure_keeps_the_role_change_and_says_so() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    studio.cluster.answer_rancher(
        Method::POST,
        "/projectroletemplatebindings",
        StatusCode::INTERNAL_SERVER_ERROR,
        json!({ "message": "down" }),
    );
    let admin = studio_person(&studio, "Lakshmi Anand", None, "admin").await?;
    let asha = studio_person(&studio, "Asha Rao", Some("asha@reva.example"), "student").await?;

    let (status, body) = change_role(&studio, &manager(admin, false), asha, "researcher").await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["cluster"], "failed");
    assert_eq!(held(&studio, asha).await?, ["researcher"]);
    Ok(())
}

#[tokio::test]
async fn a_role_that_is_not_built_in_is_refused_and_nothing_changes() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    let admin = studio_person(&studio, "Lakshmi Anand", None, "admin").await?;
    let meera = studio_person(&studio, "Meera Iyer", Some("meera@reva.example"), "faculty").await?;
    sqlx::query(
        "INSERT INTO roles (id, key, name, description, scope) VALUES ($1, 'ta', 'TA', 'Helps', 'global')",
    )
    .bind(Uuid::now_v7())
    .execute(studio.db.db().pool())
    .await?;

    let (status, body) = change_role(&studio, &manager(admin, false), meera, "ta").await?;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(held(&studio, meera).await?, ["faculty"]);
    Ok(())
}

#[tokio::test]
async fn disabling_turns_cluster_access_off_then_sign_in_off() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    studio.cluster.answer_rancher(
        Method::GET,
        "/users/u-asha01",
        StatusCode::OK,
        json!({ "id": "u-asha01", "username": "asha", "enabled": true }),
    );
    studio.cluster.answer_rancher(
        Method::PUT,
        "/users/u-asha01",
        StatusCode::OK,
        json!({ "id": "u-asha01", "enabled": false }),
    );
    let admin = studio_person(&studio, "Lakshmi Anand", None, "admin").await?;
    let asha = studio_person(&studio, "Asha Rao", Some("asha@reva.example"), "student").await?;

    let (status, body) = sign_in(&studio, &manager(admin, true), asha, true).await?;

    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert!(disabled(&studio, asha).await?);
    assert_eq!(studio.cluster.writes()[0].path, "/v3/users/u-asha01");
    Ok(())
}

#[tokio::test]
async fn disabling_leaves_sign_in_on_when_the_cluster_cannot_be_turned_off() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    let admin = studio_person(&studio, "Lakshmi Anand", None, "admin").await?;
    let asha = studio_person(&studio, "Asha Rao", Some("asha@reva.example"), "student").await?;

    let (status, body) = sign_in(&studio, &manager(admin, false), asha, true).await?;

    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|text| text.contains("Nothing was changed"))
    );
    assert!(!disabled(&studio, asha).await?);
    Ok(())
}

#[tokio::test]
async fn disabling_someone_without_cluster_access_only_turns_sign_in_off() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    let admin = studio_person(&studio, "Lakshmi Anand", None, "admin").await?;
    let meera = studio_person(&studio, "Meera Iyer", Some("meera@reva.example"), "faculty").await?;

    let (status, _) = sign_in(&studio, &manager(admin, false), meera, true).await?;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(disabled(&studio, meera).await?);
    let (status, _) = sign_in(&studio, &manager(admin, false), meera, false).await?;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!disabled(&studio, meera).await?);
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn nobody_can_change_their_own_role() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    let admin = studio_person(&studio, "Lakshmi Anand", None, "admin").await?;
    studio_person(&studio, "Ravi Kumar", None, "admin").await?;

    let (status, body) = change_role(&studio, &manager(admin, false), admin, "faculty").await?;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "changing_your_own_role");
    assert_eq!(held(&studio, admin).await?, ["admin"]);
    Ok(())
}

#[tokio::test]
async fn management_is_a_role_people_can_be_given() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    let admin = studio_person(&studio, "Lakshmi Anand", None, "admin").await?;
    let dean = studio_person(&studio, "Asha Rao", None, "faculty").await?;

    let (status, body) = change_role(&studio, &manager(admin, false), dean, "management").await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(held(&studio, dean).await?, ["management"]);
    Ok(())
}

#[tokio::test]
async fn nobody_can_disable_themselves() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    let admin = studio_person(&studio, "Lakshmi Anand", None, "admin").await?;

    let (status, _) = sign_in(&studio, &manager(admin, true), admin, true).await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert!(!disabled(&studio, admin).await?);
    Ok(())
}

#[tokio::test]
async fn disabling_leaves_sign_in_on_when_rancher_refuses_the_switch_off() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    studio.cluster.answer_rancher(
        Method::GET,
        "/users/u-asha01",
        StatusCode::OK,
        json!({ "id": "u-asha01", "username": "asha", "enabled": true }),
    );
    studio.cluster.answer_rancher(
        Method::PUT,
        "/users/u-asha01",
        StatusCode::INTERNAL_SERVER_ERROR,
        json!({ "message": "down" }),
    );
    let admin = studio_person(&studio, "Lakshmi Anand", None, "admin").await?;
    let asha = studio_person(&studio, "Asha Rao", Some("asha@reva.example"), "student").await?;

    let (status, body) = sign_in(&studio, &manager(admin, true), asha, true).await?;

    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    assert!(!disabled(&studio, asha).await?);
    Ok(())
}

#[tokio::test]
async fn enabling_again_leaves_cluster_access_off() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    studio.cluster.answer_rancher(
        Method::GET,
        "/users/u-asha01",
        StatusCode::OK,
        json!({ "id": "u-asha01", "username": "asha", "enabled": true }),
    );
    studio.cluster.answer_rancher(
        Method::PUT,
        "/users/u-asha01",
        StatusCode::OK,
        json!({ "id": "u-asha01", "enabled": false }),
    );
    let admin = studio_person(&studio, "Lakshmi Anand", None, "admin").await?;
    let asha = studio_person(&studio, "Asha Rao", Some("asha@reva.example"), "student").await?;
    let (status, body) = sign_in(&studio, &manager(admin, true), asha, true).await?;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let turned_off = studio.cluster.writes().len();

    let (status, body) = sign_in(&studio, &manager(admin, true), asha, false).await?;

    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert!(!disabled(&studio, asha).await?);
    assert_eq!(studio.cluster.writes().len(), turned_off);
    assert!(
        studio
            .cluster
            .writes()
            .iter()
            .all(|seen| seen.body["enabled"] != json!(true))
    );
    Ok(())
}

#[tokio::test]
async fn disabling_never_switches_off_a_cluster_account_two_people_would_share() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    let admin = studio_person(&studio, "Lakshmi Anand", None, "admin").await?;
    let asha = studio_person(&studio, "Asha Rao", Some("asha@reva.example"), "student").await?;
    studio_person(
        &studio,
        "Asha Kumar",
        Some("asha@students.reva.example"),
        "faculty",
    )
    .await?;

    let (status, body) = sign_in(&studio, &manager(admin, true), asha, true).await?;

    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|text| text.contains("same cluster username asha"))
    );
    assert!(!disabled(&studio, asha).await?);
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

use std::error::Error;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_clusterops::READ;
use studio_plugin::UserId;
use uuid::Uuid;

use crate::access::rancher;
use crate::support::{Studio, TestResult, administrator, holding, operator};

pub async fn studio_person(
    studio: &Studio,
    name: &str,
    email: Option<&str>,
    role: &str,
) -> Result<Uuid, Box<dyn Error>> {
    let id = Uuid::now_v7();
    let pool = studio.db.db().pool();
    sqlx::query("INSERT INTO users (id, display_name, email) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(name)
        .bind(email)
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO role_assignments (id, user_id, role_id, scope, source)
         SELECT $1, $2, id, 'global', 'admin' FROM roles WHERE key = $3",
    )
    .bind(Uuid::now_v7())
    .bind(id)
    .bind(role)
    .execute(pool)
    .await?;
    Ok(id)
}

async fn switch(
    studio: &Studio,
    caller: &studio_plugin::Caller,
    person: Uuid,
    on: bool,
) -> Result<(StatusCode, Value), Box<dyn Error>> {
    studio
        .send(
            false,
            caller,
            Method::PUT,
            &format!("/access/accounts/{person}"),
            Some(json!({ "on": on })),
        )
        .await
}

async fn admin(studio: &Studio) -> Result<UserId, Box<dyn Error>> {
    studio.person("Lakshmi Anand").await
}

#[tokio::test]
async fn shows_who_has_cluster_access_by_the_name_before_the_at_sign() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    let asha = studio_person(&studio, "Asha Rao", Some("Asha@reva.example"), "student").await?;
    let old = studio_person(&studio, "Old Account", Some("old@reva.example"), "student").await?;
    let meera = studio_person(&studio, "Meera Iyer", Some("meera@reva.example"), "faculty").await?;
    let user = admin(&studio).await?;

    let (status, body) = studio
        .send(
            false,
            &holding(user, &[READ]),
            Method::GET,
            "/access/accounts",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    let of = |id: Uuid| {
        body["accounts"]
            .as_array()
            .and_then(|accounts| {
                accounts
                    .iter()
                    .find(|account| account["user"] == json!(id))
                    .cloned()
            })
            .unwrap_or_default()
    };
    assert_eq!(
        of(asha),
        json!({ "user": asha, "username": "asha", "on": true })
    );
    assert_eq!(of(old)["on"], false);
    assert_eq!(of(meera)["on"], false);
    assert_eq!(of(user.as_uuid())["username"], Value::Null);
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn turning_access_on_creates_the_rancher_user_with_the_roles_for_their_studio_role()
-> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    for (path, body) in [
        ("/users", json!({ "id": "u-meera1", "username": "meera" })),
        (
            "/globalrolebindings",
            json!({ "id": "grb-9", "userId": "u-meera1", "globalRoleId": "user-base" }),
        ),
        (
            "/projectroletemplatebindings",
            json!({ "id": "p-inf:prtb-9", "projectId": "local:p-inf", "roleTemplateId": "inference-researcher" }),
        ),
    ] {
        studio
            .cluster
            .answer_rancher(Method::POST, path, StatusCode::CREATED, body);
    }
    let meera = studio_person(
        &studio,
        "Meera Iyer",
        Some("meera@reva.example"),
        "researcher",
    )
    .await?;
    let user = admin(&studio).await?;

    let (status, record) = switch(&studio, &operator(user), meera, true).await?;

    assert_eq!(status, StatusCode::OK, "{record}");
    assert_eq!(record["outcome"], "done");
    assert_eq!(record["kind"], "add_user");
    assert_eq!(record["reason"], "Cluster access turned on from People");
    let writes = studio.cluster.writes();
    let paths: Vec<&str> = writes.iter().map(|seen| seen.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/v3/users",
            "/v3/globalrolebindings",
            "/v3/projectroletemplatebindings",
            "/v3/projectroletemplatebindings",
        ]
    );
    assert_eq!(
        writes[0].body,
        json!({ "username": "meera", "name": "Meera Iyer", "enabled": true, "mustChangePassword": true })
    );
    assert_eq!(
        writes[2].body,
        json!({ "projectId": "local:p-inf", "userId": "u-meera1", "roleTemplateId": "inference-researcher" })
    );
    assert_eq!(
        writes[3].body,
        json!({ "projectId": "local:p-ft", "userId": "u-meera1", "roleTemplateId": "finetune-researcher" })
    );
    Ok(())
}

#[tokio::test]
async fn turning_access_on_again_reactivates_the_rancher_user() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    studio.cluster.answer_rancher(
        Method::GET,
        "/users/u-gone01",
        StatusCode::OK,
        json!({ "id": "u-gone01", "username": "old", "enabled": false }),
    );
    studio.cluster.answer_rancher(
        Method::PUT,
        "/users/u-gone01",
        StatusCode::OK,
        json!({ "id": "u-gone01", "enabled": true }),
    );
    let old = studio_person(&studio, "Old Account", Some("old@reva.example"), "student").await?;
    let user = admin(&studio).await?;

    let (status, record) = switch(&studio, &operator(user), old, true).await?;

    assert_eq!(status, StatusCode::OK, "{record}");
    assert_eq!(record["kind"], "activate_user");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].path, "/v3/users/u-gone01");
    assert_eq!(writes[0].body["enabled"], true);
    Ok(())
}

#[tokio::test]
async fn turning_access_off_deactivates_the_rancher_user_and_needs_the_high_risk_right()
-> TestResult {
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
    let asha = studio_person(&studio, "Asha Rao", Some("asha@reva.example"), "student").await?;
    let user = admin(&studio).await?;

    let (refused, body) = switch(&studio, &operator(user), asha, false).await?;
    assert_eq!(refused, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(studio.cluster.writes().len(), 0);

    let (status, record) = switch(&studio, &administrator(user), asha, false).await?;

    assert_eq!(status, StatusCode::OK, "{record}");
    assert_eq!(record["kind"], "deactivate_user");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].path, "/v3/users/u-asha01");
    assert_eq!(writes[0].body["enabled"], false);
    Ok(())
}

#[tokio::test]
async fn never_switches_a_cluster_account_two_people_would_share() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    studio_person(&studio, "Asha Rao", Some("asha@reva.example"), "student").await?;
    let namesake = studio_person(
        &studio,
        "Asha Menon",
        Some("asha@elsewhere.example"),
        "student",
    )
    .await?;
    let user = admin(&studio).await?;

    let (off, body) = switch(&studio, &administrator(user), namesake, false).await?;
    let (on, _) = switch(&studio, &administrator(user), namesake, true).await?;

    assert_eq!(off, StatusCode::CONFLICT, "{body}");
    assert_eq!(on, StatusCode::CONFLICT);
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|text| text.contains("same cluster username asha"))
    );
    assert_eq!(studio.cluster.writes().len(), 0);
    assert_eq!(studio.recorded().await?.len(), 0);
    Ok(())
}

#[tokio::test]
async fn says_so_when_there_is_nothing_to_switch() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    let asha = studio_person(&studio, "Asha Rao", Some("asha@reva.example"), "student").await?;
    let meera = studio_person(&studio, "Meera Iyer", Some("meera@reva.example"), "faculty").await?;
    let nameless = studio_person(&studio, "No Email", None, "student").await?;
    let user = admin(&studio).await?;

    let (already_on, _) = switch(&studio, &administrator(user), asha, true).await?;
    let (already_off, _) = switch(&studio, &administrator(user), meera, false).await?;
    let (no_name, body) = switch(&studio, &administrator(user), nameless, true).await?;

    assert_eq!(already_on, StatusCode::CONFLICT);
    assert_eq!(already_off, StatusCode::CONFLICT);
    assert_eq!(no_name, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|text| text.contains("no email address"))
    );
    assert_eq!(studio.cluster.writes().len(), 0);
    assert_eq!(studio.recorded().await?.len(), 0);
    Ok(())
}

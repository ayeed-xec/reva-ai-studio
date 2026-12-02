use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::secret::SecretString;
use studio_cluster::kubernetes::ClusterError;
use studio_cluster::rancher::{BindingFilter, RancherClient};

use crate::recorder::{Recorder, TOKEN, TestResult};

async fn rancher() -> Result<(Recorder, RancherClient), Box<dyn std::error::Error>> {
    let recorder = Recorder::start().await?;
    let client = RancherClient::new(&recorder.base, SecretString::new(TOKEN))?;
    Ok((recorder, client))
}

#[tokio::test]
async fn finds_a_user_by_username_with_the_bearer_token() -> TestResult {
    let (recorder, client) = rancher().await?;
    recorder.answer(
        Method::GET,
        "/v3/users",
        StatusCode::OK,
        &json!({ "type": "collection", "data": [{ "id": "u-abc12", "username": "asha", "name": "Asha Rao", "enabled": true }] }),
    );

    let users = client.users(Some("asha")).await?;

    let seen = recorder.only()?;
    assert_eq!(users[0].id, "u-abc12");
    assert_eq!(seen.query, "username=asha");
    assert_eq!(seen.authorization, format!("Bearer {TOKEN}"));
    Ok(())
}

#[tokio::test]
async fn lists_role_bindings_filtered_by_project_and_user() -> TestResult {
    let (recorder, client) = rancher().await?;
    recorder.answer(
        Method::GET,
        "/v3/projectroletemplatebindings",
        StatusCode::OK,
        &json!({ "data": [{ "id": "p-1:prtb-1", "projectId": "local:p-1", "userId": "u-abc12", "roleTemplateId": "inference-student" }] }),
    );
    recorder.answer(
        Method::GET,
        "/v3/globalrolebindings",
        StatusCode::OK,
        &json!({ "data": [{ "id": "grb-1", "userId": "u-abc12", "globalRoleId": "user-base" }] }),
    );

    let project = client
        .project_role_bindings(BindingFilter {
            project_id: Some("local:p-1"),
            user_id: Some("u-abc12"),
        })
        .await?;
    let global = client.global_role_bindings(Some("u-abc12")).await?;

    let seen = recorder.seen();
    assert_eq!(project[0].role_template_id, "inference-student");
    assert_eq!(global[0].global_role_id, "user-base");
    assert_eq!(seen[0].query, "projectId=local%3Ap-1&userId=u-abc12");
    assert_eq!(seen[1].query, "userId=u-abc12");
    Ok(())
}

#[tokio::test]
async fn follows_rancher_pages_only_on_the_same_server() -> TestResult {
    let (recorder, client) = rancher().await?;
    let next = recorder.base.join("/v3/projects/page-2")?;
    recorder.answer(
        Method::GET,
        "/v3/projects",
        StatusCode::OK,
        &json!({ "data": [{ "id": "local:p-1", "name": "Inference", "clusterId": "local" }], "pagination": { "next": next.as_str() } }),
    );
    recorder.answer(
        Method::GET,
        "/v3/projects/page-2",
        StatusCode::OK,
        &json!({ "data": [{ "id": "local:p-2", "name": "Fine-Tuning", "clusterId": "local" }] }),
    );

    let projects = client.projects("local").await?;

    assert_eq!(projects.len(), 2);
    assert_eq!(recorder.seen()[0].query, "clusterId=local");
    Ok(())
}

#[tokio::test]
async fn reads_cluster_details_and_token_metadata_but_never_the_token_value() -> TestResult {
    let (recorder, client) = rancher().await?;
    recorder.answer(
        Method::GET,
        "/v3/clusters/local",
        StatusCode::OK,
        &json!({ "id": "local", "name": "local", "state": "active", "version": { "gitVersion": "v1.34.1" } }),
    );
    recorder.answer(
        Method::GET,
        "/v3/tokens",
        StatusCode::OK,
        &json!({ "data": [{ "name": "token-x1", "userId": "u-abc12", "token": "never-read", "expired": false, "lastUsedAt": "2026-12-01T09:00:00Z" }] }),
    );

    let cluster = client.cluster("local").await?;
    let tokens = client.tokens().await?;

    assert_eq!(
        cluster
            .and_then(|cluster| cluster.version)
            .map(|version| version.git_version)
            .as_deref(),
        Some("v1.34.1")
    );
    assert_eq!(tokens[0].name, "token-x1");
    assert!(!format!("{:?}", tokens[0]).contains("never-read"));
    Ok(())
}

#[tokio::test]
async fn deletes_a_token_by_name() -> TestResult {
    let (recorder, client) = rancher().await?;
    recorder.answer(
        Method::DELETE,
        "/v3/tokens/token-x1",
        StatusCode::NO_CONTENT,
        &json!(null),
    );

    let deleted = client.delete_token("token-x1").await?;
    let missing = client.delete_token("token-gone").await?;

    assert!(deleted);
    assert!(!missing);
    assert_eq!(recorder.seen()[0].method, Method::DELETE);
    Ok(())
}

#[tokio::test]
async fn creates_a_user_who_must_change_the_password_and_sets_none() -> TestResult {
    let (recorder, client) = rancher().await?;
    recorder.answer(
        Method::POST,
        "/v3/users",
        StatusCode::CREATED,
        &json!({ "id": "u-new01", "username": "asha", "name": "Asha Rao", "enabled": true }),
    );

    let user = client.create_user("asha", "Asha Rao").await?;

    let seen = recorder.only()?;
    assert_eq!(user.id, "u-new01");
    assert_eq!(
        seen.body,
        json!({ "username": "asha", "name": "Asha Rao", "enabled": true, "mustChangePassword": true })
    );
    Ok(())
}

#[tokio::test]
async fn binds_and_unbinds_roles_by_id() -> TestResult {
    let (recorder, client) = rancher().await?;
    recorder.answer(
        Method::POST,
        "/v3/globalrolebindings",
        StatusCode::CREATED,
        &json!({ "id": "grb-1", "userId": "u-new01", "globalRoleId": "user-base" }),
    );
    recorder.answer(
        Method::POST,
        "/v3/projectroletemplatebindings",
        StatusCode::CREATED,
        &json!({ "id": "p-1:prtb-1", "projectId": "local:p-1", "userId": "u-new01", "roleTemplateId": "inference-student" }),
    );
    recorder.answer(
        Method::DELETE,
        "/v3/projectroletemplatebindings/p-1:prtb-1",
        StatusCode::NO_CONTENT,
        &json!(null),
    );

    client
        .create_global_role_binding("u-new01", "user-base")
        .await?;
    client
        .create_project_role_binding("local:p-1", "u-new01", "inference-student")
        .await?;
    let removed = client.delete_project_role_binding("p-1:prtb-1").await?;
    let refused = client.delete_project_role_binding("../tokens").await;

    let seen = recorder.seen();
    assert!(removed);
    assert!(matches!(refused, Err(ClusterError::Invalid(_))));
    assert_eq!(
        seen[0].body,
        json!({ "userId": "u-new01", "globalRoleId": "user-base" })
    );
    assert_eq!(
        seen[1].body,
        json!({ "projectId": "local:p-1", "userId": "u-new01", "roleTemplateId": "inference-student" })
    );
    assert_eq!(seen.len(), 3);
    Ok(())
}

#[tokio::test]
async fn deactivates_a_user_by_putting_the_whole_user_back_with_enabled_false() -> TestResult {
    let (recorder, client) = rancher().await?;
    recorder.answer(
        Method::GET,
        "/v3/users/u-abc12",
        StatusCode::OK,
        &json!({ "id": "u-abc12", "username": "asha", "enabled": true, "links": { "self": "x" } }),
    );
    recorder.answer(
        Method::PUT,
        "/v3/users/u-abc12",
        StatusCode::OK,
        &json!({ "id": "u-abc12", "enabled": false }),
    );

    let changed = client.set_user_enabled("u-abc12", false).await?;
    let missing = client.set_user_enabled("u-gone", false).await?;

    let seen = recorder.seen();
    assert!(changed);
    assert!(!missing);
    assert_eq!(seen[1].method, Method::PUT);
    assert_eq!(seen[1].body["enabled"], false);
    assert_eq!(seen[1].body["username"], "asha");
    Ok(())
}

#[tokio::test]
async fn lists_project_role_templates() -> TestResult {
    let (recorder, client) = rancher().await?;
    recorder.answer(
        Method::GET,
        "/v3/roletemplates",
        StatusCode::OK,
        &json!({ "data": [{ "id": "inference-student", "name": "Inference Student", "builtin": false }] }),
    );

    let templates = client.role_templates("project").await?;

    assert_eq!(templates[0].name, "Inference Student");
    assert_eq!(recorder.only()?.query, "context=project");
    Ok(())
}

#[tokio::test]
async fn reports_a_refused_rancher_token_as_unauthenticated() -> TestResult {
    let (recorder, client) = rancher().await?;
    recorder.answer(
        Method::GET,
        "/v3/users",
        StatusCode::UNAUTHORIZED,
        &json!({ "message": "must authenticate" }),
    );

    let result = client.users(None).await;

    assert!(matches!(result, Err(ClusterError::Unauthenticated)));
    Ok(())
}

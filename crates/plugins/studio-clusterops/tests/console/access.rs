use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_clusterops::READ;

use crate::support::{Studio, TestResult, administrator, holding, operator};

fn rancher(studio: &Studio) {
    let cluster = &studio.cluster;
    cluster.answer_rancher(
        Method::GET,
        "/users",
        StatusCode::OK,
        json!({ "data": [
            { "id": "u-asha01", "username": "asha", "name": "Asha Rao", "enabled": true },
            { "id": "u-diya01", "username": "diya", "name": "Diya Nair", "enabled": true },
            { "id": "u-root01", "username": "lakshmi-admin", "name": "Lakshmi Anand", "enabled": true },
            { "id": "u-gone01", "username": "old", "name": "Old Account", "enabled": false },
        ] }),
    );
    cluster.answer_rancher(
        Method::GET,
        "/globalrolebindings",
        StatusCode::OK,
        json!({ "data": [
            { "id": "grb-1", "userId": "u-asha01", "globalRoleId": "user-base" },
            { "id": "grb-2", "userId": "u-diya01", "globalRoleId": "user-base" },
            { "id": "grb-3", "userId": "u-root01", "globalRoleId": "admin" },
        ] }),
    );
    cluster.answer_rancher(
        Method::GET,
        "/projectroletemplatebindings",
        StatusCode::OK,
        json!({ "data": [
            { "id": "p-inf:prtb-1", "projectId": "local:p-inf", "userId": "u-asha01", "roleTemplateId": "inference-student" },
            { "id": "p-inf:prtb-2", "projectId": "local:p-inf", "userId": "u-diya01", "roleTemplateId": "inference-student" },
            { "id": "p-inf:prtb-3", "projectId": "local:p-inf", "userId": "u-diya01", "roleTemplateId": "project-member" },
        ] }),
    );
    cluster.answer_rancher(
        Method::GET,
        "/roletemplates",
        StatusCode::OK,
        json!({ "data": [
            { "id": "inference-student", "name": "Inference Student" },
            { "id": "inference-researcher", "name": "Inference Researcher" },
            { "id": "inference-all", "name": "vLLM Inference - All Tiers" },
            { "id": "finetune-researcher", "name": "Finetune Researcher" },
            { "id": "project-member", "name": "Project Member", "builtin": true },
        ] }),
    );
    cluster.answer_rancher(
        Method::GET,
        "/projects",
        StatusCode::OK,
        json!({ "data": [
            { "id": "local:p-inf", "name": "Inference", "clusterId": "local" },
            { "id": "local:p-ft", "name": "Fine-Tuning", "clusterId": "local" },
        ] }),
    );
}

fn add_meera() -> Value {
    json!({ "kind": "add_user", "username": "meera", "display_name": "Meera Iyer" })
}

fn give(username: &str, role: &str) -> Value {
    json!({ "kind": "assign_role", "username": username, "role": role })
}

#[tokio::test]
async fn lists_people_with_their_access_in_plain_words_and_key_metadata_only() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    studio.cluster.answer_rancher(
        Method::GET,
        "/tokens",
        StatusCode::OK,
        json!({ "data": [
            { "name": "token-a", "userId": "u-asha01", "token": "never-shown-value", "description": "laptop", "expired": false, "lastUsedAt": "2026-12-01T09:00:00Z" },
            { "name": "token-b", "userId": "u-asha01", "description": "UI Session", "expired": false, "lastUsedAt": "2026-12-02T09:00:00Z" },
            { "name": "token-c", "userId": "u-diya01", "expired": true },
        ] }),
    );
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(
            false,
            &holding(user, &[READ]),
            Method::GET,
            "/access/people",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!body.to_string().contains("never-shown-value"));
    let asha = &body["people"][0];
    assert_eq!(asha["roles"][0]["plain"], "Can use the student model");
    assert_eq!(asha["basic_sign_in_only"], true);
    assert_eq!(
        asha["key"],
        json!({ "present": true, "last_used": "2026-12-01T09:00:00Z" })
    );
    assert_eq!(body["people"][1]["key"]["present"], false);
    assert_eq!(body["people"][1]["other_roles"], json!(["Project Member"]));
    assert_eq!(body["people"][2]["extra_access"], json!(["Administrator"]));
    assert_eq!(body["people"][3]["active"], false);
    assert_eq!(body["roles"][3]["plain"], "Can fine-tune");
    Ok(())
}

#[tokio::test]
async fn shows_role_definitions_read_only_with_the_warning_about_rancher_s_role_editor()
-> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    let user = studio.person("Ravi Kumar").await?;

    let (status, body) = studio
        .send(
            false,
            &holding(user, &[READ]),
            Method::GET,
            "/access/roles",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["roles"][2]["plain"],
        "Can use both the student and the researcher models"
    );
    assert!(
        body["warning"]
            .as_str()
            .is_some_and(|text| text.contains("empties it"))
    );
    let (denied, _) = studio
        .send(
            false,
            &administrator(user),
            Method::PUT,
            "/access/roles",
            Some(json!({})),
        )
        .await?;
    assert_eq!(denied, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn previewing_a_new_person_says_that_no_password_is_set_or_shown() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);

    let (status, plan) = studio.preview(&add_meera()).await?;

    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["risk"], "normal");
    assert_eq!(plan["summary"], "Add meera to Rancher");
    let impact = plan["impact"].to_string();
    assert!(impact.contains("basic sign-in only"), "{impact}");
    assert!(impact.contains("No password is set here"), "{impact}");
    assert!(impact.contains("approved secure channel"), "{impact}");
    assert_eq!(plan["after"]["user"]["global_role"], "User-Base");
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn adding_a_person_creates_the_user_then_binds_user_base_and_sends_no_password() -> TestResult
{
    let studio = Studio::start().await?;
    rancher(&studio);
    studio.cluster.answer_rancher(
        Method::POST,
        "/users",
        StatusCode::CREATED,
        json!({ "id": "u-meera1", "username": "meera" }),
    );
    studio.cluster.answer_rancher(
        Method::POST,
        "/globalrolebindings",
        StatusCode::CREATED,
        json!({ "id": "grb-9", "userId": "u-meera1", "globalRoleId": "user-base" }),
    );
    let (_, plan) = studio.preview(&add_meera()).await?;
    let user = studio.person("Lakshmi Anand").await?;

    let (status, record) = studio
        .apply(
            &operator(user),
            false,
            &add_meera(),
            &plan,
            "New research student",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{record}");
    assert_eq!(record["outcome"], "done");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0].path, "/v3/users");
    assert_eq!(
        writes[0].body,
        json!({ "username": "meera", "name": "Meera Iyer", "enabled": true, "mustChangePassword": true })
    );
    assert_eq!(writes[1].path, "/v3/globalrolebindings");
    assert_eq!(
        writes[1].body,
        json!({ "userId": "u-meera1", "globalRoleId": "user-base" })
    );
    assert!(
        !writes
            .iter()
            .any(|seen| seen.body.to_string().contains("assword\":\""))
    );
    Ok(())
}

#[tokio::test]
async fn refuses_to_add_a_person_without_a_reason_and_sends_nothing() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    let (_, plan) = studio.preview(&add_meera()).await?;
    let user = studio.person("Lakshmi Anand").await?;

    let (status, body) = studio
        .apply(&operator(user), false, &add_meera(), &plan, "  ", None)
        .await?;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "reason_required");
    assert_eq!(studio.cluster.writes().len(), 0);
    assert_eq!(studio.recorded().await?.len(), 0);
    Ok(())
}

#[tokio::test]
async fn a_dry_run_console_adds_nobody_and_records_the_check() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    let (_, plan) = studio.preview(&add_meera()).await?;
    let user = studio.person("Lakshmi Anand").await?;

    let (status, record) = studio
        .apply(&operator(user), true, &add_meera(), &plan, "Practice", None)
        .await?;

    assert_eq!(status, StatusCode::OK, "{record}");
    assert_eq!(record["outcome"], "dry_run");
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn says_so_when_the_person_already_has_an_account() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);

    let (status, body) = studio
        .preview(&json!({ "kind": "add_user", "username": "asha", "display_name": "Asha Rao" }))
        .await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|text| text.contains("already has a Rancher account"))
    );
    Ok(())
}

#[tokio::test]
async fn giving_a_role_previews_in_plain_words_and_binds_the_role_in_the_right_project()
-> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    studio.cluster.answer_rancher(
        Method::POST,
        "/projectroletemplatebindings",
        StatusCode::CREATED,
        json!({ "id": "p-inf:prtb-9", "projectId": "local:p-inf", "roleTemplateId": "inference-researcher" }),
    );
    let action = give("asha", "inference_researcher");

    let (status, plan) = studio.preview(&action).await?;

    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["summary"], "Give asha the role Inference Researcher");
    assert_eq!(plan["before"]["can"], json!(["Can use the student model"]));
    assert_eq!(
        plan["after"]["can"],
        json!(["Can use the student model", "Can use the researcher model"])
    );
    let user = studio.person("Lakshmi Anand").await?;
    let (status, record) = studio
        .apply(
            &operator(user),
            false,
            &action,
            &plan,
            "Approved researcher",
            None,
        )
        .await?;
    assert_eq!(status, StatusCode::OK, "{record}");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].path, "/v3/projectroletemplatebindings");
    assert_eq!(
        writes[0].body,
        json!({ "projectId": "local:p-inf", "userId": "u-asha01", "roleTemplateId": "inference-researcher" })
    );
    Ok(())
}

#[tokio::test]
async fn all_tiers_is_resolved_by_its_name_and_carries_the_authorisation_warning() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);

    let (status, plan) = studio.preview(&give("asha", "inference_all_tiers")).await?;

    assert_eq!(status, StatusCode::OK, "{plan}");
    assert!(plan["impact"].to_string().contains("explicitly authorised"));
    Ok(())
}

#[tokio::test]
async fn fine_tuning_goes_in_the_fine_tuning_project_and_never_to_students() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);

    let (status, body) = studio.preview(&give("asha", "finetune_researcher")).await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "not_allowed");
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|text| text.contains("students may not fine-tune"))
    );
    Ok(())
}

#[tokio::test]
async fn a_second_role_for_the_same_person_is_rejected_as_nothing_to_change() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);

    let (status, body) = studio.preview(&give("asha", "inference_student")).await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "nothing_to_change");
    Ok(())
}

#[tokio::test]
async fn removing_a_role_deletes_exactly_that_binding() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    studio.cluster.answer_rancher(
        Method::DELETE,
        "/projectroletemplatebindings/p-inf:prtb-1",
        StatusCode::NO_CONTENT,
        json!(null),
    );
    let action = json!({ "kind": "remove_role", "username": "asha", "role": "inference_student" });

    let (status, plan) = studio.preview(&action).await?;
    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["after"]["can"], json!([]));
    let user = studio.person("Lakshmi Anand").await?;
    let (status, record) = studio
        .apply(
            &operator(user),
            false,
            &action,
            &plan,
            "Left the course",
            None,
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{record}");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].method, Method::DELETE);
    assert_eq!(
        writes[0].path,
        "/v3/projectroletemplatebindings/p-inf:prtb-1"
    );
    Ok(())
}

#[tokio::test]
async fn deactivating_needs_the_high_risk_permission_and_the_typed_username() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    let action = json!({ "kind": "deactivate_user", "username": "diya" });
    let (_, plan) = studio.preview(&action).await?;
    let user = studio.person("Lakshmi Anand").await?;

    let (without_permission, body) = studio
        .apply(&operator(user), false, &action, &plan, "Left", Some("diya"))
        .await?;
    let (wrong_name, wrong) = studio
        .apply(
            &administrator(user),
            false,
            &action,
            &plan,
            "Left",
            Some("asha"),
        )
        .await?;

    assert_eq!(plan["risk"], "high");
    assert_eq!(plan["confirm_by_typing"], "diya");
    assert_eq!(without_permission, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "high_risk_not_allowed");
    assert_eq!(wrong_name, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(wrong["code"], "not_confirmed");
    assert_eq!(studio.cluster.writes().len(), 0);
    Ok(())
}

#[tokio::test]
async fn deactivating_puts_the_user_back_disabled_and_a_dry_run_does_not() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);
    studio.cluster.answer_rancher(
        Method::GET,
        "/users/u-diya01",
        StatusCode::OK,
        json!({ "id": "u-diya01", "username": "diya", "enabled": true }),
    );
    studio.cluster.answer_rancher(
        Method::PUT,
        "/users/u-diya01",
        StatusCode::OK,
        json!({ "id": "u-diya01", "enabled": false }),
    );
    let action = json!({ "kind": "deactivate_user", "username": "diya" });
    let (_, plan) = studio.preview(&action).await?;
    let user = studio.person("Lakshmi Anand").await?;

    let (_, practice) = studio
        .apply(
            &administrator(user),
            true,
            &action,
            &plan,
            "Left",
            Some("diya"),
        )
        .await?;
    assert_eq!(practice["outcome"], "dry_run");
    assert_eq!(studio.cluster.writes().len(), 0);
    let (status, record) = studio
        .apply(
            &administrator(user),
            false,
            &action,
            &plan,
            "Left the course",
            Some("diya"),
        )
        .await?;

    assert_eq!(status, StatusCode::OK, "{record}");
    let writes = studio.cluster.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].method, Method::PUT);
    assert_eq!(writes[0].path, "/v3/users/u-diya01");
    assert_eq!(writes[0].body["enabled"], false);
    Ok(())
}

#[tokio::test]
async fn never_deactivates_a_rancher_administrator() -> TestResult {
    let studio = Studio::start().await?;
    rancher(&studio);

    let (status, body) = studio
        .preview(&json!({ "kind": "deactivate_user", "username": "lakshmi-admin" }))
        .await?;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "not_allowed");
    Ok(())
}

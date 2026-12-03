use axum::body::to_bytes;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use std::collections::BTreeSet;
use studio_auth::config::IdentityConfig;
use studio_auth::error::AuthError;
use studio_auth::groups::{Admission, GroupClaim, UnmappedAccount};

use studio_auth::persona::Persona;
use studio_auth::roles::RoleKey;

use crate::support::{ACCESS_CONTACT, FIXTURE_ISSUER, STUDENT_GROUPS, TestResult, oidc_config};

fn keys(personas: &[Persona]) -> BTreeSet<RoleKey> {
    personas.iter().copied().map(RoleKey::from).collect()
}

const ALL_GROUPS: &str = r#"
"fixture-group-students" = "student"
"fixture-group-faculty" = "faculty"
"fixture-group-researchers" = "researcher"
"fixture-group-admins" = "admin"
"#;

fn admission(groups: &str) -> TestResult<Admission> {
    let config = oidc_config(FIXTURE_ISSUER, groups)?;
    Ok(Admission::new(config.groups, config.access_contact))
}

fn listed(groups: &[&str]) -> GroupClaim {
    GroupClaim::Listed(groups.iter().map(|group| (*group).to_owned()).collect())
}

#[test]
fn maps_each_configured_group_to_its_role() -> TestResult {
    let admission = admission(ALL_GROUPS)?;
    let cases = [
        ("fixture-group-students", Persona::Student),
        ("fixture-group-faculty", Persona::Faculty),
        ("fixture-group-researchers", Persona::Researcher),
        ("fixture-group-admins", Persona::Admin),
    ];

    for (group, persona) in cases {
        assert_eq!(
            admission.roles_for(&listed(&[group]))?,
            Some(keys(&[persona])),
            "{group}"
        );
    }
    Ok(())
}

#[test]
fn ignores_directory_groups_that_are_not_configured() -> TestResult {
    let admission = admission(STUDENT_GROUPS)?;

    let roles = admission.roles_for(&listed(&[
        "fixture-group-unrelated",
        "fixture-group-students",
    ]))?;

    assert_eq!(roles, Some(keys(&[Persona::Student])));
    Ok(())
}

#[test]
fn refuses_an_unmapped_group_and_names_who_to_contact() -> TestResult {
    let admission = admission(STUDENT_GROUPS)?;

    let refused = admission
        .roles_for(&listed(&["fixture-group-unrelated"]))
        .err()
        .ok_or("an unmapped group was admitted")?;

    assert_eq!(refused.reason, UnmappedAccount::NoMappedGroup);
    assert_eq!(
        refused.to_string(),
        "Sign-in refused: your account is not in any group that REVA AI Studio gives access to. \
         Contact the RACE lab office to be given access."
    );
    Ok(())
}

#[tokio::test]
async fn an_unmapped_account_is_answered_with_forbidden_and_the_contact() -> TestResult {
    let refused = admission(STUDENT_GROUPS)?
        .roles_for(&listed(&[]))
        .err()
        .ok_or("an account without groups was admitted")?;

    let response = AuthError::from(refused).into_response();

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body = to_bytes(response.into_body(), 4096).await?;
    let body: serde_json::Value = serde_json::from_slice(&body)?;
    let message = body["error"].as_str().ok_or("no error message")?;
    assert!(message.contains(ACCESS_CONTACT), "{message}");
    Ok(())
}

#[test]
fn an_account_in_two_mapped_groups_is_given_both_roles() -> TestResult {
    let admission = admission(ALL_GROUPS)?;

    let roles = admission.roles_for(&listed(&[
        "fixture-group-faculty",
        "fixture-group-students",
    ]))?;

    assert_eq!(roles, Some(keys(&[Persona::Student, Persona::Faculty])));
    Ok(())
}

#[test]
fn refuses_an_account_whose_groups_overflow_the_token() -> TestResult {
    let refused = admission(ALL_GROUPS)?
        .roles_for(&GroupClaim::TooManyToList)
        .err()
        .ok_or("an overflowing group claim was admitted")?;

    assert_eq!(refused.reason, UnmappedAccount::TooManyGroups);
    Ok(())
}

#[test]
fn configuration_without_any_group_is_rejected() {
    let result = toml::from_str::<IdentityConfig>(
        r#"
adapter = "oidc"
issuer = "https://login.example.org/fixture-tenant/v2.0"
client_id = "fixture-client-id"
client_secret_file = "/run/secrets/oidc"
access_contact = "the RACE lab office"
groups = {}
"#,
    );

    let error = result
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();
    assert!(error.contains("maps no group to a role"), "{error}");
}

#[test]
fn without_a_group_map_every_directory_account_is_admitted_and_the_studio_decides() -> TestResult {
    let config = toml::from_str::<IdentityConfig>(
        r#"
adapter = "oidc"
issuer = "https://login.example.org/fixture-tenant/v2.0"
client_id = "fixture-client-id"
client_secret_file = "/run/secrets/oidc"
access_contact = "the RACE lab office"
"#,
    )?;
    let IdentityConfig::Oidc(oidc) = config else {
        return Err("the configuration parsed as local accounts".into());
    };
    let admission = Admission::new(oidc.groups, oidc.access_contact);

    assert_eq!(admission.roles_for(&listed(&[]))?, None);
    assert_eq!(admission.roles_for(&GroupClaim::TooManyToList)?, None);
    Ok(())
}

#[test]
fn configuration_with_a_malformed_role_key_is_rejected() {
    let result = toml::from_str::<IdentityConfig>(
        r#"
adapter = "oidc"
issuer = "https://login.example.org/fixture-tenant/v2.0"
client_id = "fixture-client-id"
client_secret_file = "/run/secrets/oidc"
access_contact = "the RACE lab office"
groups = { "fixture-group-staff" = "Staff!" }
"#,
    );

    assert!(result.is_err());
}

#[test]
fn configuration_with_a_plain_http_issuer_is_rejected() {
    let result = toml::from_str::<IdentityConfig>(
        r#"
adapter = "oidc"
issuer = "http://login.example.org/fixture-tenant/v2.0"
client_id = "fixture-client-id"
client_secret_file = "/run/secrets/oidc"
access_contact = "the RACE lab office"
groups = { "fixture-group-students" = "student" }
"#,
    );

    let error = result
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();
    assert!(error.contains("must use https"), "{error}");
}

#[test]
fn local_accounts_need_no_further_configuration() -> TestResult {
    let config: IdentityConfig = toml::from_str(r#"adapter = "local""#)?;

    assert!(matches!(config, IdentityConfig::Local(_)));
    Ok(())
}

#[test]
fn local_accounts_read_each_password_from_its_own_file() -> TestResult {
    let config: IdentityConfig = toml::from_str(
        r#"
adapter = "local"

[[accounts]]
username = "lab.admin"
display_name = "AI Lab Administrator"
persona = "admin"
password_file = "/etc/reva-studio/lab_admin_password"
"#,
    )?;

    let IdentityConfig::Local(local) = config else {
        return Err("the configuration parsed as OIDC".into());
    };
    assert_eq!(local.accounts.len(), 1);
    assert_eq!(local.accounts[0].persona, Persona::Admin);
    assert_eq!(
        local.accounts[0].password_file,
        std::path::Path::new("/etc/reva-studio/lab_admin_password")
    );
    Ok(())
}

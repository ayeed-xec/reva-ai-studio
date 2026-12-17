use axum::body::to_bytes;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use std::collections::BTreeSet;
use studio_auth::config::IdentityConfig;
use studio_auth::error::AuthError;
use studio_auth::groups::{
    AcceptedDomains, Admission, GroupClaim, INFERENCE_ONLY, InvalidDomain, SignInRules,
    UnmappedAccount,
};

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
            admission.roles_for(&listed(&[group]), None)?,
            Some(keys(&[persona])),
            "{group}"
        );
    }
    Ok(())
}

#[test]
fn ignores_directory_groups_that_are_not_configured() -> TestResult {
    let admission = admission(STUDENT_GROUPS)?;

    let roles = admission.roles_for(
        &listed(&["fixture-group-unrelated", "fixture-group-students"]),
        None,
    )?;

    assert_eq!(roles, Some(keys(&[Persona::Student])));
    Ok(())
}

#[test]
fn an_account_in_no_mapped_group_is_admitted_with_no_group_role() -> TestResult {
    let admission = admission(STUDENT_GROUPS)?;

    let roles = admission.roles_for(&listed(&["fixture-group-unrelated"]), None)?;

    assert_eq!(roles, Some(BTreeSet::new()));
    Ok(())
}

#[tokio::test]
async fn a_refused_account_is_answered_with_forbidden_and_the_contact() -> TestResult {
    let refused = admission(STUDENT_GROUPS)?
        .roles_for(&GroupClaim::TooManyToList, None)
        .err()
        .ok_or("an overflowing group claim was admitted")?;

    let response = AuthError::from(refused).into_response();

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body = to_bytes(response.into_body(), 4096).await?;
    let body: serde_json::Value = serde_json::from_slice(&body)?;
    let message = body["error"].as_str().ok_or("no error message")?;
    assert!(message.contains(ACCESS_CONTACT), "{message}");
    Ok(())
}

#[test]
fn groups_mapped_in_the_studio_replace_the_ones_in_the_configuration_file() -> TestResult {
    let admission = admission(STUDENT_GROUPS)?;
    let stored = oidc_config(FIXTURE_ISSUER, r#""fixture-group-students" = "faculty""#)?.groups;
    let claim = listed(&["fixture-group-students"]);

    assert_eq!(
        admission.roles_for(&claim, stored.as_ref())?,
        Some(keys(&[Persona::Faculty]))
    );
    assert_eq!(
        admission.roles_for(&claim, None)?,
        Some(keys(&[Persona::Student]))
    );
    Ok(())
}

fn domains(entered: &[&str]) -> Result<AcceptedDomains, InvalidDomain> {
    AcceptedDomains::try_from(
        entered
            .iter()
            .map(|domain| (*domain).to_owned())
            .collect::<Vec<_>>(),
    )
}

#[test]
fn only_the_whole_domain_after_the_at_sign_is_matched() {
    let accepted = SignInRules::default().accepted_domains;

    for email in [
        "asha@reva.edu.in",
        "Asha.Rao@REVA.EDU.IN",
        "ravi@race.reva.edu.in",
        "ravi@Race.Reva.Edu.In",
    ] {
        assert!(accepted.accepts(email), "{email}");
    }
    for email in [
        "asha@evilreva.edu.in",
        "asha@reva.edu.in.example.com",
        "asha@cs.reva.edu.in",
        "asha@reva.edu.in.",
        "asha@reva.edu",
        "asha@example.com@reva.edu.in",
        "asha@reva.edu.in@example.com",
        "@reva.edu.in",
        "reva.edu.in",
        "asha",
        "",
    ] {
        assert!(!accepted.accepts(email), "{email}");
    }
}

#[test]
fn the_built_in_rules_accept_the_two_university_domains_and_give_inference_only() {
    let rules = SignInRules::default();

    assert_eq!(
        rules.accepted_domains.as_slice(),
        ["reva.edu.in", "race.reva.edu.in"]
    );
    assert_eq!(rules.default_role, INFERENCE_ONLY);
}

#[test]
fn an_empty_list_of_domains_restricts_nobody() -> TestResult {
    let nobody_refused = domains(&[])?;
    let admission = admission(STUDENT_GROUPS)?;

    assert!(nobody_refused.accepts("anyone@example.com"));
    admission.accept_email(&nobody_refused, Some("anyone@example.com"), false)?;
    admission.accept_email(&nobody_refused, None, false)?;
    Ok(())
}

#[test]
fn entered_domains_are_tidied_and_malformed_ones_are_rejected() -> TestResult {
    let tidied = domains(&[" @REVA.edu.in ", "", "reva.edu.in", "race.reva.edu.in"])?;

    assert_eq!(tidied.as_slice(), ["reva.edu.in", "race.reva.edu.in"]);
    for malformed in [
        "reva",
        "asha@reva.edu.in",
        "reva..edu.in",
        "-reva.edu.in",
        "re va.edu.in",
        "*.reva.edu.in",
    ] {
        assert_eq!(
            domains(&[malformed]),
            Err(InvalidDomain::Malformed(malformed.to_owned())),
            "{malformed}"
        );
    }
    Ok(())
}

#[test]
fn an_email_outside_the_accepted_domains_is_refused_in_plain_words() -> TestResult {
    let admission = admission(STUDENT_GROUPS)?;
    let accepted = SignInRules::default().accepted_domains;

    admission.accept_email(&accepted, Some("asha@reva.edu.in"), true)?;
    let outside = admission
        .accept_email(&accepted, Some("asha@evilreva.edu.in"), true)
        .err()
        .ok_or("a look-alike domain was accepted")?;
    let missing = admission
        .accept_email(&accepted, None, true)
        .err()
        .ok_or("an account without an email was accepted")?;
    let unconfirmed = admission
        .accept_email(&accepted, Some("asha@reva.edu.in"), false)
        .err()
        .ok_or("an unconfirmed email was accepted")?;

    assert_eq!(
        outside.to_string(),
        "Sign-in refused: REVA AI Studio accepts only email addresses ending in \
         @reva.edu.in or @race.reva.edu.in. Contact the RACE lab office to be given access."
    );
    assert_eq!(missing.reason, outside.reason);
    assert_eq!(unconfirmed.reason, UnmappedAccount::EmailNotConfirmed);
    Ok(())
}

#[test]
fn an_account_in_two_mapped_groups_is_given_both_roles() -> TestResult {
    let admission = admission(ALL_GROUPS)?;

    let roles = admission.roles_for(
        &listed(&["fixture-group-faculty", "fixture-group-students"]),
        None,
    )?;

    assert_eq!(roles, Some(keys(&[Persona::Student, Persona::Faculty])));
    Ok(())
}

#[test]
fn refuses_an_account_whose_groups_overflow_the_token() -> TestResult {
    let refused = admission(ALL_GROUPS)?
        .roles_for(&GroupClaim::TooManyToList, None)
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

    assert_eq!(admission.roles_for(&listed(&[]), None)?, None);
    assert_eq!(admission.roles_for(&GroupClaim::TooManyToList, None)?, None);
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

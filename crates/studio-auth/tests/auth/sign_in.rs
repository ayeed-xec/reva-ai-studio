use sqlx::PgPool;
use studio_auth::error::AuthError;
use studio_auth::groups::{Admission, GroupClaim};
use studio_auth::local::NewLocalAccount;
use studio_auth::oidc::id_token::VerifiedIdentity;
use studio_auth::persona::Persona;
use studio_auth::roles::{self, Actor, NewAssignment, NewPerson, RoleError, RoleId};
use studio_auth::secret::SecretString;
use studio_auth::service;
use studio_auth::session::{NewSession, Principal};
use studio_auth::user::UserId;
use studio_plugin::{Caller, Catalogue, Permission};
use time::OffsetDateTime;

use crate::support::{
    ACCESS_CONTACT, FIXTURE_ISSUER, STUDENT_GROUPS, TestResult, accept_any_email, map_group,
    oidc_config, save_rules,
};

const REQUEST: &str = "fixture-sign-in";
const ADMIN: &str = "First.Admin@reva.edu.in";

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

fn studio_decides() -> Admission {
    Admission::new(None, ACCESS_CONTACT.to_owned())
}

fn identity(subject: &str, email: &str) -> VerifiedIdentity {
    VerifiedIdentity {
        subject: subject.to_owned(),
        display_name: "Fixture Person".to_owned(),
        email: Some(email.to_owned()),
        email_verified: true,
        groups: GroupClaim::Listed(Vec::new()),
    }
}

async fn admit(
    pool: &PgPool,
    admission: &Admission,
    who: &VerifiedIdentity,
) -> Result<NewSession, AuthError> {
    service::admit(
        pool,
        admission,
        FIXTURE_ISSUER,
        who,
        &[ADMIN.to_owned()],
        REQUEST,
        now(),
    )
    .await
}

async fn principal(pool: &PgPool, session: &NewSession) -> TestResult<Principal> {
    Ok(service::principal(pool, &session.token, now())
        .await?
        .ok_or("the session does not sign anyone in")?)
}

struct Administrator {
    caller: Caller,
}

impl Administrator {
    async fn new(pool: &PgPool) -> TestResult<Self> {
        let user = local_person(pool, "fixture.admin", Persona::Admin).await?;
        Ok(Self {
            caller: Caller::new(
                studio_plugin::UserId::from_uuid(user.as_uuid()),
                [Permission::ROLES_MANAGE],
            ),
        })
    }

    fn actor(&self) -> Actor<'_> {
        Actor {
            caller: &self.caller,
            request_id: REQUEST,
        }
    }
}

async fn local_person(pool: &PgPool, username: &str, persona: Persona) -> TestResult<UserId> {
    Ok(service::create_local_account(
        pool,
        NewLocalAccount {
            username: username.to_owned(),
            password: SecretString::new("fixture password for sign-in"),
            display_name: username.to_owned(),
            persona,
        },
        now(),
    )
    .await?)
}

async fn role_id(pool: &PgPool, persona: Persona) -> TestResult<RoleId> {
    Ok(roles::roles(pool)
        .await?
        .into_iter()
        .find(|role| role.key.as_str() == persona.key())
        .ok_or("the built-in role is missing")?
        .id)
}

fn no_catalogue() -> Catalogue {
    Catalogue::new(Vec::new(), Vec::new())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_first_sign_in_without_a_group_map_gives_the_person_inference_only(
    pool: PgPool,
) -> TestResult {
    let session = admit(
        &pool,
        &studio_decides(),
        &identity("sub-asha", "asha@reva.edu.in"),
    )
    .await?;

    let signed_in = principal(&pool, &session).await?;
    assert_eq!(signed_in.roles, ["Inference only"]);
    let mut permissions: Vec<&str> = signed_in
        .grants
        .iter()
        .map(|grant| grant.permission.as_str())
        .collect();
    permissions.sort_unstable();
    assert_eq!(
        permissions,
        [
            "chat.use",
            "gateway.use",
            "gateway.view_own_usage",
            "notifications.set_preferences",
            "releases.view",
            "shell.navigate",
        ]
    );
    let listed = service::users(&pool).await?;
    assert!(listed[0].signed_in_at.is_some());
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_role_set_in_the_studio_is_kept_at_the_next_sign_in(pool: PgPool) -> TestResult {
    let admin = Administrator::new(&pool).await?;
    let asha = identity("sub-asha", "asha@reva.edu.in");
    let first = admit(&pool, &studio_decides(), &asha).await?;
    let user = principal(&pool, &first).await?.user_id;
    roles::assign(
        &pool,
        &admin.actor(),
        &no_catalogue(),
        NewAssignment {
            user,
            role: role_id(&pool, Persona::Faculty).await?,
            scope: None,
            expires_at: None,
        },
        now(),
    )
    .await?;

    let again = admit(&pool, &studio_decides(), &asha).await?;

    assert_eq!(principal(&pool, &again).await?.roles, ["Faculty"]);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_person_added_by_an_admin_is_matched_by_email_and_keeps_the_given_role(
    pool: PgPool,
) -> TestResult {
    let admin = Administrator::new(&pool).await?;
    let added = roles::add_person(
        &pool,
        &admin.actor(),
        &no_catalogue(),
        NewPerson {
            display_name: "Meera Iyer".to_owned(),
            email: "Meera.Iyer@reva.edu.in".to_owned(),
            role: role_id(&pool, Persona::Faculty).await?,
        },
        now(),
    )
    .await?;

    let session = admit(
        &pool,
        &studio_decides(),
        &identity("sub-meera", "meera.iyer@reva.edu.in"),
    )
    .await?;

    let signed_in = principal(&pool, &session).await?;
    assert_eq!(signed_in.user_id, added);
    assert_eq!(signed_in.roles, ["Faculty"]);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn an_email_the_provider_does_not_vouch_for_never_takes_over_an_added_person(
    pool: PgPool,
) -> TestResult {
    let admin = Administrator::new(&pool).await?;
    let added = roles::add_person(
        &pool,
        &admin.actor(),
        &no_catalogue(),
        NewPerson {
            display_name: "Meera Iyer".to_owned(),
            email: "meera.iyer@reva.edu.in".to_owned(),
            role: role_id(&pool, Persona::Faculty).await?,
        },
        now(),
    )
    .await?;
    let guest = VerifiedIdentity {
        email_verified: false,
        ..identity("sub-guest", "meera.iyer@reva.edu.in")
    };
    accept_any_email(&pool).await?;

    let session = admit(&pool, &studio_decides(), &guest).await?;

    let signed_in = principal(&pool, &session).await?;
    assert_ne!(signed_in.user_id, added);
    assert_eq!(signed_in.roles, ["Inference only"]);
    let meera = service::users(&pool)
        .await?
        .into_iter()
        .find(|user| user.id == added)
        .ok_or("the added person is gone")?;
    assert!(meera.signed_in_at.is_none());
    assert_eq!(meera.roles[0].name, "Faculty");
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn an_account_named_in_the_settings_is_the_same_person_with_a_password_or_single_sign_on(
    pool: PgPool,
) -> TestResult {
    let mut accounts = Vec::new();
    for username in [ADMIN, "demo.admin@reva.edu.in"] {
        accounts.push(
            service::create_local_account(
                &pool,
                NewLocalAccount {
                    username: username.to_owned(),
                    password: SecretString::new("fixture admin password"),
                    display_name: "Fixture admin".to_owned(),
                    persona: Persona::Admin,
                },
                now(),
            )
            .await?,
        );
    }

    let unverified = VerifiedIdentity {
        email_verified: false,
        ..identity("sub-unverified", ADMIN)
    };
    accept_any_email(&pool).await?;
    let stranger = admit(&pool, &studio_decides(), &unverified).await?;
    let unnamed = admit(
        &pool,
        &studio_decides(),
        &identity("sub-demo", "demo.admin@reva.edu.in"),
    )
    .await?;
    let named = admit(
        &pool,
        &studio_decides(),
        &identity("sub-admin", &ADMIN.to_lowercase()),
    )
    .await?;

    assert_ne!(stranger.user_id, accounts[0]);
    assert_ne!(unnamed.user_id, accounts[1]);
    assert_eq!(named.user_id, accounts[0]);
    let people = service::users(&pool).await?;
    let admin = people
        .iter()
        .find(|person| person.id == accounts[0])
        .ok_or("the admin is gone")?;
    assert_eq!(admin.roles[0].name, "Admin");
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn the_same_email_cannot_be_added_twice(pool: PgPool) -> TestResult {
    let admin = Administrator::new(&pool).await?;
    let student = role_id(&pool, Persona::Student).await?;
    let person = |email: &str| NewPerson {
        display_name: "Ravi Kumar".to_owned(),
        email: email.to_owned(),
        role: student,
    };
    roles::add_person(
        &pool,
        &admin.actor(),
        &no_catalogue(),
        person("ravi@reva.edu.in"),
        now(),
    )
    .await?;

    let again = roles::add_person(
        &pool,
        &admin.actor(),
        &no_catalogue(),
        person("RAVI@reva.edu.in"),
        now(),
    )
    .await;

    assert!(matches!(again, Err(RoleError::EmailTaken(_))), "{again:?}");
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_disabled_person_is_signed_out_and_cannot_sign_in_until_enabled(
    pool: PgPool,
) -> TestResult {
    let asha = identity("sub-asha", "asha@reva.edu.in");
    let session = admit(&pool, &studio_decides(), &asha).await?;
    let user = principal(&pool, &session).await?.user_id;

    assert!(service::set_disabled(&pool, user, true, now()).await?);

    assert!(
        service::principal(&pool, &session.token, now())
            .await?
            .is_none()
    );
    assert!(
        service::principal_of_user(&pool, user, now())
            .await?
            .is_none()
    );
    let refused = admit(&pool, &studio_decides(), &asha).await.err();
    assert!(matches!(refused, Some(AuthError::Disabled)), "{refused:?}");
    service::set_disabled(&pool, user, false, now()).await?;
    admit(&pool, &studio_decides(), &asha).await?;
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn disabling_queues_a_durable_clean_up_job_for_each_plugin(pool: PgPool) -> TestResult {
    let user = local_person(&pool, "fixture.cleanup", Persona::Student).await?;

    service::set_disabled(&pool, user, true, now()).await?;

    let kinds: Vec<String> =
        sqlx::query_scalar("SELECT kind FROM jobs WHERE payload->>'user' = $1 ORDER BY kind")
            .bind(user.as_uuid().to_string())
            .fetch_all(&pool)
            .await?;
    let mut expected: Vec<String> = studio_plugin::events::DISABLED_ACCOUNT_JOBS
        .iter()
        .map(|kind| (*kind).to_owned())
        .collect();
    expected.sort();
    assert_eq!(kinds, expected);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_disabled_local_account_cannot_sign_in(pool: PgPool) -> TestResult {
    let user = local_person(&pool, "fixture.teacher", Persona::Faculty).await?;
    service::set_disabled(&pool, user, true, now()).await?;

    let refused = service::sign_in_local(
        &pool,
        "fixture.teacher",
        SecretString::new("fixture password for sign-in"),
        now(),
    )
    .await
    .err();

    assert!(matches!(refused, Some(AuthError::Disabled)), "{refused:?}");
    Ok(())
}

fn in_groups(subject: &str, email: &str, groups: &[&str]) -> VerifiedIdentity {
    VerifiedIdentity {
        groups: GroupClaim::Listed(groups.iter().map(|group| (*group).to_owned()).collect()),
        ..identity(subject, email)
    }
}

async fn roles_of(pool: &PgPool, session: &NewSession) -> TestResult<Vec<String>> {
    let mut roles = principal(pool, session).await?.roles;
    roles.sort();
    Ok(roles)
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn with_a_group_map_an_account_in_no_mapped_group_gets_inference_only(
    pool: PgPool,
) -> TestResult {
    let config = oidc_config(FIXTURE_ISSUER, STUDENT_GROUPS)?;
    let mapped = Admission::new(config.groups, config.access_contact);

    let session = admit(
        &pool,
        &mapped,
        &in_groups("sub-asha", "asha@reva.edu.in", &["fixture-group-unrelated"]),
    )
    .await?;

    assert_eq!(roles_of(&pool, &session).await?, ["Inference only"]);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn an_email_outside_the_accepted_domains_is_refused_before_an_account_exists(
    pool: PgPool,
) -> TestResult {
    for email in [
        "asha@evilreva.edu.in",
        "asha@reva.edu.in.example.com",
        "asha@example.com",
    ] {
        let refused = admit(&pool, &studio_decides(), &identity("sub-asha", email))
            .await
            .err();

        assert!(
            matches!(refused, Some(AuthError::AccessRefused(_))),
            "{email}: {refused:?}"
        );
    }
    let unconfirmed = VerifiedIdentity {
        email_verified: false,
        ..identity("sub-ravi", "ravi@reva.edu.in")
    };
    let without_email = VerifiedIdentity {
        email: None,
        ..identity("sub-meera", "meera@reva.edu.in")
    };
    assert!(admit(&pool, &studio_decides(), &unconfirmed).await.is_err());
    assert!(
        admit(&pool, &studio_decides(), &without_email)
            .await
            .is_err()
    );
    assert_eq!(service::users(&pool).await?.len(), 0);

    admit(
        &pool,
        &studio_decides(),
        &identity("sub-kiran", "Kiran@RACE.Reva.Edu.In"),
    )
    .await?;
    assert_eq!(service::users(&pool).await?.len(), 1);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn the_accepted_domains_saved_in_the_studio_replace_the_built_in_ones(
    pool: PgPool,
) -> TestResult {
    save_rules(&pool, &["partner.example.org"], "inference_only").await?;

    let partner = admit(
        &pool,
        &studio_decides(),
        &identity("sub-partner", "guest@partner.example.org"),
    )
    .await;
    let university = admit(
        &pool,
        &studio_decides(),
        &identity("sub-asha", "asha@reva.edu.in"),
    )
    .await;

    assert!(partner.is_ok());
    assert!(matches!(university, Err(AuthError::AccessRefused(_))));
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn the_default_role_saved_in_the_studio_is_given_to_people_in_no_mapped_group(
    pool: PgPool,
) -> TestResult {
    save_rules(&pool, &["reva.edu.in"], "student").await?;

    let session = admit(
        &pool,
        &studio_decides(),
        &identity("sub-asha", "asha@reva.edu.in"),
    )
    .await?;

    assert_eq!(roles_of(&pool, &session).await?, ["Student"]);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_group_mapped_in_the_studio_gives_its_role_and_takes_it_back_when_the_group_goes(
    pool: PgPool,
) -> TestResult {
    map_group(&pool, "fixture-group-faculty", "faculty").await?;
    let member = in_groups("sub-asha", "asha@reva.edu.in", &["fixture-group-faculty"]);
    let left = in_groups("sub-asha", "asha@reva.edu.in", &[]);

    let joined = admit(&pool, &studio_decides(), &member).await?;
    let after_joining = roles_of(&pool, &joined).await?;
    let gone = admit(&pool, &studio_decides(), &left).await?;
    let after_leaving = roles_of(&pool, &gone).await?;
    let back = admit(&pool, &studio_decides(), &member).await?;
    let after_returning = roles_of(&pool, &back).await?;

    assert_eq!(after_joining, ["Faculty"]);
    assert_eq!(after_leaving, ["Inference only"]);
    assert_eq!(after_returning, ["Faculty"]);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_role_given_by_hand_is_kept_when_the_person_leaves_a_mapped_group(
    pool: PgPool,
) -> TestResult {
    let admin = Administrator::new(&pool).await?;
    map_group(&pool, "fixture-group-faculty", "faculty").await?;
    let member = in_groups("sub-asha", "asha@reva.edu.in", &["fixture-group-faculty"]);
    let joined = admit(&pool, &studio_decides(), &member).await?;
    roles::assign(
        &pool,
        &admin.actor(),
        &no_catalogue(),
        NewAssignment {
            user: joined.user_id,
            role: role_id(&pool, Persona::Researcher).await?,
            scope: None,
            expires_at: None,
        },
        now(),
    )
    .await?;

    let gone = admit(
        &pool,
        &studio_decides(),
        &in_groups("sub-asha", "asha@reva.edu.in", &[]),
    )
    .await?;

    assert_eq!(roles_of(&pool, &gone).await?, ["Researcher"]);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn groups_mapped_in_the_studio_are_used_in_place_of_the_configuration_file(
    pool: PgPool,
) -> TestResult {
    let config = oidc_config(FIXTURE_ISSUER, STUDENT_GROUPS)?;
    let from_file = Admission::new(config.groups, config.access_contact);
    let member = in_groups("sub-asha", "asha@reva.edu.in", &["fixture-group-students"]);

    let by_file = admit(&pool, &from_file, &member).await?;
    let file_roles = roles_of(&pool, &by_file).await?;
    map_group(&pool, "fixture-group-students", "researcher").await?;
    let by_studio = admit(&pool, &from_file, &member).await?;
    let studio_roles = roles_of(&pool, &by_studio).await?;

    assert_eq!(file_roles, ["Student"]);
    assert_eq!(studio_roles, ["Researcher"]);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn too_many_groups_to_list_is_still_refused_when_groups_are_mapped(
    pool: PgPool,
) -> TestResult {
    map_group(&pool, "fixture-group-faculty", "faculty").await?;
    let overflowing = VerifiedIdentity {
        groups: GroupClaim::TooManyToList,
        ..identity("sub-asha", "asha@reva.edu.in")
    };

    let refused = admit(&pool, &studio_decides(), &overflowing).await.err();

    assert!(
        matches!(refused, Some(AuthError::AccessRefused(_))),
        "{refused:?}"
    );
    Ok(())
}

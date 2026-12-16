use sqlx::PgPool;
use studio_auth::error::AuthError;
use studio_auth::groups::{Admission, GroupClaim};
use studio_auth::local::NewLocalAccount;
use studio_auth::oidc::id_token::VerifiedIdentity;
use studio_auth::persona::Persona;
use studio_auth::roles::{self, Actor, Holders, NewAssignment, NewPerson, RoleError, RoleId};
use studio_auth::secret::SecretString;
use studio_auth::service;
use studio_auth::session::{NewSession, Principal};
use studio_auth::user::UserId;
use studio_plugin::{Caller, Catalogue, Permission};
use time::OffsetDateTime;

use crate::support::{ACCESS_CONTACT, FIXTURE_ISSUER, STUDENT_GROUPS, TestResult, oidc_config};

const REQUEST: &str = "fixture-sign-in";
const ADMIN: &str = "First.Admin@reva.example";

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
async fn a_first_sign_in_without_a_group_map_makes_the_person_a_student(
    pool: PgPool,
) -> TestResult {
    let session = admit(
        &pool,
        &studio_decides(),
        &identity("sub-asha", "asha@reva.example"),
    )
    .await?;

    let signed_in = principal(&pool, &session).await?;
    assert_eq!(signed_in.roles, ["Student"]);
    let listed = service::users(&pool).await?;
    assert!(listed[0].signed_in_at.is_some());
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_role_set_in_the_studio_is_kept_at_the_next_sign_in(pool: PgPool) -> TestResult {
    let admin = Administrator::new(&pool).await?;
    let asha = identity("sub-asha", "asha@reva.example");
    let first = admit(&pool, &studio_decides(), &asha).await?;
    let user = principal(&pool, &first).await?.user_id;
    let student = roles::holders(&pool, Holders::OfPerson(user))
        .await?
        .pop()
        .ok_or("the first sign-in gave no role")?;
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
    roles::unassign(&pool, &admin.actor(), &no_catalogue(), student.id, now()).await?;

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
            email: "Meera.Iyer@reva.example".to_owned(),
            role: role_id(&pool, Persona::Faculty).await?,
        },
        now(),
    )
    .await?;

    let session = admit(
        &pool,
        &studio_decides(),
        &identity("sub-meera", "meera.iyer@reva.example"),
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
            email: "meera.iyer@reva.example".to_owned(),
            role: role_id(&pool, Persona::Faculty).await?,
        },
        now(),
    )
    .await?;
    let guest = VerifiedIdentity {
        email_verified: false,
        ..identity("sub-guest", "meera.iyer@reva.example")
    };

    let session = admit(&pool, &studio_decides(), &guest).await?;

    let signed_in = principal(&pool, &session).await?;
    assert_ne!(signed_in.user_id, added);
    assert_eq!(signed_in.roles, ["Student"]);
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
    for username in [ADMIN, "demo.admin@reva.example"] {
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
    let stranger = admit(&pool, &studio_decides(), &unverified).await?;
    let unnamed = admit(
        &pool,
        &studio_decides(),
        &identity("sub-demo", "demo.admin@reva.example"),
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
        person("ravi@reva.example"),
        now(),
    )
    .await?;

    let again = roles::add_person(
        &pool,
        &admin.actor(),
        &no_catalogue(),
        person("RAVI@reva.example"),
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
    let asha = identity("sub-asha", "asha@reva.example");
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

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn with_a_group_map_an_account_in_no_mapped_group_is_still_refused(
    pool: PgPool,
) -> TestResult {
    let config = oidc_config(FIXTURE_ISSUER, STUDENT_GROUPS)?;
    let mapped = Admission::new(config.groups, config.access_contact);

    let refused = admit(&pool, &mapped, &identity("sub-asha", "asha@reva.example"))
        .await
        .err();

    assert!(
        matches!(refused, Some(AuthError::AccessRefused(_))),
        "{refused:?}"
    );
    assert_eq!(service::users(&pool).await?.len(), 0);
    Ok(())
}

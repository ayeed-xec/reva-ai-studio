use std::collections::{BTreeMap, BTreeSet};

use sqlx::PgPool;
use studio_auth::groups::{Admission, GroupClaim};
use studio_auth::local::NewLocalAccount;
use studio_auth::persona::Persona;
use studio_auth::roles::{
    self, Actor, ChangeAction, Holders, NewAssignment, Role, RoleDraft, RoleEdit, RoleError,
    RoleKey, RoleScope, RoleSource,
};
use studio_auth::secret::SecretString;
use studio_auth::service;
use studio_auth::user::UserId;
use studio_plugin::{Caller, Catalogue, Permission, Scope};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::support::{FIXTURE_ISSUER, TestResult, oidc_config};

const REQUEST: &str = "fixture-request-1";

struct Admin {
    user: UserId,
    caller: Caller,
    catalogue: Catalogue,
}

impl Admin {
    async fn new(pool: &PgPool) -> TestResult<Self> {
        let user = person(pool, "Fixture Admin", Persona::Admin).await?;
        let catalogue = catalogue(pool).await?;
        let caller = Caller::new(plugin_user(user), catalogue.permissions());
        Ok(Self {
            user,
            caller,
            catalogue,
        })
    }

    fn actor(&self) -> Actor<'_> {
        Actor {
            caller: &self.caller,
            request_id: REQUEST,
        }
    }
}

fn plugin_user(user: UserId) -> studio_plugin::UserId {
    studio_plugin::UserId::from_uuid(user.as_uuid())
}

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

async fn catalogue(pool: &PgPool) -> TestResult<Catalogue> {
    let mut names = BTreeSet::new();
    for role in roles::roles(pool).await? {
        names.extend(role.permissions);
    }
    let known: Vec<Permission> = names
        .into_iter()
        .map(|name| Permission::new(Box::leak(name.into_boxed_str())))
        .collect();
    Ok(Catalogue::new(known.clone(), known))
}

async fn person(pool: &PgPool, name: &str, persona: Persona) -> TestResult<UserId> {
    Ok(service::create_local_account(
        pool,
        NewLocalAccount {
            username: name.to_lowercase().replace(' ', "."),
            password: SecretString::new("fixture password for roles"),
            display_name: name.to_owned(),
            persona,
        },
        now(),
    )
    .await?)
}

async fn directory_person(pool: &PgPool, name: &str) -> TestResult<UserId> {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, $2)")
        .bind(id)
        .bind(name)
        .execute(pool)
        .await?;
    Ok(UserId::from_uuid(id))
}

async fn role(pool: &PgPool, key: &str) -> TestResult<Role> {
    Ok(roles::roles(pool)
        .await?
        .into_iter()
        .find(|role| role.key.as_str() == key)
        .ok_or("the role is missing")?)
}

async fn held(pool: &PgPool, user: UserId) -> TestResult<Vec<(String, RoleSource)>> {
    let mut held: Vec<(String, RoleSource)> = roles::holders(pool, Holders::OfPerson(user))
        .await?
        .into_iter()
        .map(|assignment| (assignment.role.name, assignment.source))
        .collect();
    held.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(held)
}

async fn sync(pool: &PgPool, user: UserId, keys: &[&str]) -> TestResult {
    let keys = keys
        .iter()
        .map(|key| RoleKey::try_from((*key).to_owned()))
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut transaction = pool.begin().await?;
    roles::sync_directory(&mut transaction, user, &keys, REQUEST, now()).await?;
    transaction.commit().await?;
    Ok(())
}

fn draft(name: &str, scope: RoleScope, permissions: &[&str]) -> RoleDraft {
    RoleDraft {
        name: name.to_owned(),
        description: "Fixture role".to_owned(),
        scope,
        permissions: permissions.iter().map(|name| (*name).to_owned()).collect(),
    }
}

fn global(user: UserId, role: &Role) -> NewAssignment {
    NewAssignment {
        user,
        role: role.id,
        scope: None,
        expires_at: None,
    }
}

async fn admin_assignment(pool: &PgPool, user: UserId) -> TestResult<roles::AssignmentId> {
    Ok(roles::holders(pool, Holders::OfPerson(user))
        .await?
        .into_iter()
        .find(|assignment| assignment.role.key.as_str() == "admin")
        .ok_or("no Admin role")?
        .id)
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn builtin_roles_keep_todays_permissions(pool: PgPool) -> TestResult {
    let builtin: BTreeMap<String, (RoleScope, Vec<String>)> = roles::roles(&pool)
        .await?
        .into_iter()
        .filter(|role| role.builtin)
        .map(|role| {
            let mut permissions = role.permissions;
            permissions.sort();
            (role.key.to_string(), (role.scope, permissions))
        })
        .collect();

    let expected: BTreeMap<String, (RoleScope, Vec<String>)> = [
        (
            "admin",
            RoleScope::Global,
            &[
                "admin.configure",
                "admin.view_audit",
                "admin.view_backups",
                "booking.book_card",
                "booking.manage",
                "booking.see_sizes",
                "chat.use",
                "clusterops.high_risk",
                "clusterops.read",
                "clusterops.write",
                "compute.research",
                "datasets.oversee",
                "datasets.publish",
                "datasets.store_more",
                "datasets.use",
                "extensions.install",
                "finetune.inspect_jobs",
                "gateway.configure",
                "gateway.use",
                "gateway.use_research_models",
                "gateway.view_own_usage",
                "grading.extend",
                "grading.release",
                "grading.review",
                "insights.view",
                "insights.view_people",
                "insights.weekly_report",
                "kaggle.gpu",
                "kaggle.use",
                "labs.author",
                "labs.browse_library",
                "labs.create",
                "labs.edit_library",
                "labs.manage_library",
                "labs.manage_team",
                "labs.publish",
                "models.own",
                "models.review",
                "monitoring.acknowledge",
                "monitoring.view",
                "monitoring.view_usage",
                "notebooks.open",
                "notifications.configure",
                "notifications.set_preferences",
                "people.approve_request",
                "people.import_roster",
                "people.list_faculty",
                "people.list_users",
                "people.manage_cohorts",
                "people.view_roster",
                "planner.book",
                "planner.manage",
                "planner.request",
                "planner.view",
                "queue.approve_window",
                "releases.view",
                "roles.manage",
                "roles.view",
                "settings.features",
                "settings.manage",
                "shell.navigate",
            ][..],
        ),
        (
            "batch_teacher",
            RoleScope::Batch,
            &[
                "finetune.open_lab_window",
                "gateway.view_batch_usage",
                "grading.extend",
                "grading.release",
                "grading.review",
                "labs.publish",
                "notebooks.view_student_versions",
                "people.import_roster",
                "people.view_own_cohorts",
                "people.view_roster",
            ],
        ),
        (
            "faculty",
            RoleScope::Global,
            &[
                "booking.book_card",
                "booking.book_lab_card",
                "booking.see_sizes",
                "chat.use",
                "compute.research",
                "datasets.publish",
                "datasets.store_more",
                "datasets.use",
                "extensions.install",
                "finetune.open_lab_window",
                "finetune.run",
                "gateway.use",
                "gateway.view_own_usage",
                "insights.weekly_report",
                "kaggle.gpu",
                "kaggle.use",
                "labs.browse_library",
                "labs.create",
                "labs.edit_library",
                "notebooks.open",
                "notifications.set_preferences",
                "people.endorse_request",
                "people.teach",
                "people.view_own_cohorts",
                "planner.book",
                "planner.view",
                "releases.view",
                "shell.navigate",
            ],
        ),
        (
            "lab_lead",
            RoleScope::Lab,
            &[
                "grading.extend",
                "grading.release",
                "grading.review",
                "labs.author",
                "labs.manage_team",
                "labs.publish",
                "people.list_faculty",
            ],
        ),
        ("lab_teacher", RoleScope::Lab, &["labs.publish"]),
        (
            "management",
            RoleScope::Global,
            &[
                "booking.book_card",
                "gateway.use",
                "insights.view",
                "insights.weekly_report",
                "shell.navigate",
            ],
        ),
        (
            "researcher",
            RoleScope::Global,
            &[
                "booking.book_card",
                "booking.book_researcher_slice",
                "booking.queue_job",
                "booking.see_sizes",
                "chat.use",
                "compute.research",
                "compute.research_finetune",
                "datasets.store_more",
                "datasets.use",
                "finetune.run",
                "finetune.run_research",
                "gateway.use",
                "gateway.use_research_models",
                "gateway.view_own_usage",
                "kaggle.gpu",
                "kaggle.use",
                "models.own",
                "notifications.set_preferences",
                "people.request_compute",
                "queue.submit",
                "releases.view",
                "shell.navigate",
            ],
        ),
        (
            "inference_only",
            RoleScope::Global,
            &[
                "chat.use",
                "gateway.use",
                "gateway.view_own_usage",
                "notifications.set_preferences",
                "releases.view",
                "shell.navigate",
            ],
        ),
        (
            "student",
            RoleScope::Global,
            &[
                "booking.see_sizes",
                "chat.use",
                "datasets.use",
                "gateway.use",
                "gateway.view_own_usage",
                "grading.submit",
                "kaggle.gpu",
                "kaggle.use",
                "labs.open",
                "notebooks.open",
                "notifications.set_preferences",
                "people.request_batch",
                "people.request_compute",
                "planner.request",
                "planner.view",
                "releases.view",
                "shell.navigate",
            ],
        ),
        (
            "teaching_assistant",
            RoleScope::Batch,
            &[
                "grading.review",
                "people.view_own_cohorts",
                "people.view_roster",
            ],
        ),
    ]
    .into_iter()
    .map(|(key, scope, permissions)| {
        (
            key.to_owned(),
            (
                scope,
                permissions.iter().map(|name| (*name).to_owned()).collect(),
            ),
        )
    })
    .collect();
    assert_eq!(builtin, expected);
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn migration_gives_each_user_the_role_of_their_persona(pool: PgPool) -> TestResult {
    studio_db::MIGRATOR.run(&pool).await?;
    studio_db::MIGRATOR.undo(&pool, 14).await?;
    let (faculty, admin) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query(
        "INSERT INTO users (id, persona, display_name) VALUES ($1, 'faculty', 'Fixture Faculty'), ($2, 'admin', 'Fixture Admin')",
    )
    .bind(faculty)
    .bind(admin)
    .execute(&pool)
    .await?;
    sqlx::query(
        "INSERT INTO oidc_identities (issuer, subject, user_id) VALUES ('https://login.example.org', 'fixture-subject-1', $1)",
    )
    .bind(admin)
    .execute(&pool)
    .await?;

    studio_db::MIGRATOR.run(&pool).await?;

    assert_eq!(
        held(&pool, UserId::from_uuid(faculty)).await?,
        [("Faculty".to_owned(), RoleSource::System)]
    );
    assert_eq!(
        held(&pool, UserId::from_uuid(admin)).await?,
        [("Admin".to_owned(), RoleSource::Directory)]
    );
    Ok(())
}

#[sqlx::test(migrations = false)]
async fn down_migration_restores_persona(pool: PgPool) -> TestResult {
    studio_db::MIGRATOR.run(&pool).await?;
    let both = directory_person(&pool, "Fixture Both").await?;
    let neither = directory_person(&pool, "Fixture Neither").await?;
    roles::ensure_role(&pool, both, Persona::Researcher, now()).await?;
    roles::ensure_role(&pool, both, Persona::Faculty, now()).await?;

    studio_db::MIGRATOR.undo(&pool, 14).await?;

    let personas: Vec<(String, String)> = sqlx::query_as(
        "SELECT display_name, persona::text FROM users WHERE id IN ($1, $2) ORDER BY display_name",
    )
    .bind(both.as_uuid())
    .bind(neither.as_uuid())
    .fetch_all(&pool)
    .await?;
    assert_eq!(
        personas,
        [
            ("Fixture Both".to_owned(), "faculty".to_owned()),
            ("Fixture Neither".to_owned(), "student".to_owned()),
        ]
    );
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn person_in_two_mapped_groups_signs_in_with_both_roles(pool: PgPool) -> TestResult {
    let config = oidc_config(
        FIXTURE_ISSUER,
        "\"fixture-group-faculty\" = \"faculty\"\n\"fixture-group-researchers\" = \"researcher\"",
    )?;
    let admission = Admission::new(config.groups, config.access_contact);
    let user = directory_person(&pool, "Fixture Both").await?;

    let keys = admission
        .roles_for(
            &GroupClaim::Listed(vec![
                "fixture-group-faculty".to_owned(),
                "fixture-group-researchers".to_owned(),
            ]),
            None,
        )?
        .ok_or("the group map was not read")?;
    let mut transaction = pool.begin().await?;
    roles::sync_directory(&mut transaction, user, &keys, REQUEST, now()).await?;
    transaction.commit().await?;

    assert_eq!(
        held(&pool, user).await?,
        [
            ("Faculty".to_owned(), RoleSource::Directory),
            ("Researcher".to_owned(), RoleSource::Directory),
        ]
    );
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn batch_role_cannot_be_assigned_globally(pool: PgPool) -> TestResult {
    let admin = Admin::new(&pool).await?;
    let student = person(&pool, "Fixture Student", Persona::Student).await?;
    let assistant = role(&pool, "teaching_assistant").await?;

    let refused = roles::assign(
        &pool,
        &admin.actor(),
        &admin.catalogue,
        global(student, &assistant),
        now(),
    )
    .await
    .err();

    assert!(
        matches!(refused, Some(RoleError::BatchOnly(_))),
        "{refused:?}"
    );
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn global_role_cannot_be_assigned_to_a_batch(pool: PgPool) -> TestResult {
    let admin = Admin::new(&pool).await?;
    let student = person(&pool, "Fixture Student", Persona::Student).await?;
    let faculty = role(&pool, "faculty").await?;

    let refused = roles::assign(
        &pool,
        &admin.actor(),
        &admin.catalogue,
        NewAssignment {
            scope: Some(Scope::Batch(Uuid::now_v7())),
            ..global(student, &faculty)
        },
        now(),
    )
    .await
    .err();

    assert!(
        matches!(refused, Some(RoleError::GlobalOnly(_))),
        "{refused:?}"
    );
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn builtin_role_cannot_be_deleted(pool: PgPool) -> TestResult {
    let admin = Admin::new(&pool).await?;
    let student = role(&pool, "student").await?;

    let refused = roles::delete_role(&pool, &admin.actor(), &admin.catalogue, student.id, now())
        .await
        .err();

    assert!(
        matches!(refused, Some(RoleError::BuiltinDeleted(_))),
        "{refused:?}"
    );
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn role_with_holders_cannot_be_deleted(pool: PgPool) -> TestResult {
    let admin = Admin::new(&pool).await?;
    let student = person(&pool, "Fixture Student", Persona::Student).await?;
    let helper = roles::create_role(
        &pool,
        &admin.actor(),
        &admin.catalogue,
        draft("Lab helper", RoleScope::Global, &["chat.use"]),
        now(),
    )
    .await?;
    roles::assign(
        &pool,
        &admin.actor(),
        &admin.catalogue,
        global(student, &helper),
        now(),
    )
    .await?;

    let refused = roles::delete_role(&pool, &admin.actor(), &admin.catalogue, helper.id, now())
        .await
        .err();

    assert!(
        matches!(refused, Some(RoleError::InUse { holders: 1, .. })),
        "{refused:?}"
    );
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn admin_role_keeps_roles_manage(pool: PgPool) -> TestResult {
    let admin = Admin::new(&pool).await?;
    let role = role(&pool, "admin").await?;

    let refused = roles::edit_role(
        &pool,
        &admin.actor(),
        &admin.catalogue,
        role.id,
        RoleEdit {
            name: role.name.clone(),
            description: role.description.clone(),
            permissions: role
                .permissions
                .iter()
                .filter(|name| *name != "roles.manage")
                .cloned()
                .collect(),
        },
        now(),
    )
    .await
    .err();

    assert!(
        matches!(refused, Some(RoleError::AdminKeepsRolesManage)),
        "{refused:?}"
    );
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn last_admin_cannot_remove_their_own_admin_role(pool: PgPool) -> TestResult {
    let admin = Admin::new(&pool).await?;
    let own = admin_assignment(&pool, admin.user).await?;

    let refused = roles::unassign(&pool, &admin.actor(), &admin.catalogue, own, now())
        .await
        .err();

    assert!(matches!(refused, Some(RoleError::LastAdmin)), "{refused:?}");
    assert_eq!(
        held(&pool, admin.user).await?,
        [("Admin".to_owned(), RoleSource::System)]
    );
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn two_admins_removing_each_other_at_once_leave_one(pool: PgPool) -> TestResult {
    let first = Admin::new(&pool).await?;
    let second_user = person(&pool, "Fixture Second Admin", Persona::Admin).await?;
    let second = Admin {
        user: second_user,
        caller: Caller::new(plugin_user(second_user), first.catalogue.permissions()),
        catalogue: first.catalogue.clone(),
    };
    let first_role = admin_assignment(&pool, first.user).await?;
    let second_role = admin_assignment(&pool, second.user).await?;

    let (first_actor, second_actor) = (first.actor(), second.actor());
    let (one, other) = tokio::join!(
        roles::unassign(&pool, &first_actor, &first.catalogue, second_role, now()),
        roles::unassign(&pool, &second_actor, &second.catalogue, first_role, now()),
    );

    let outcomes = [one, other];
    assert_eq!(outcomes.iter().filter(|outcome| outcome.is_ok()).count(), 1);
    assert!(
        outcomes
            .iter()
            .any(|outcome| matches!(outcome, Err(RoleError::LastAdmin)))
    );
    let admins = roles::holders(&pool, Holders::OfRole(role(&pool, "admin").await?.id)).await?;
    assert_eq!(admins.len(), 1);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn delegate_cannot_grant_a_permission_they_lack(pool: PgPool) -> TestResult {
    let admin = Admin::new(&pool).await?;
    let delegate = person(&pool, "Fixture Delegate", Persona::Faculty).await?;
    let student = person(&pool, "Fixture Student", Persona::Student).await?;
    let caller = Caller::new(
        plugin_user(delegate),
        [Permission::ROLES_MANAGE, Permission::new("chat.use")],
    );
    let actor = Actor {
        caller: &caller,
        request_id: REQUEST,
    };

    let configurer = roles::create_role(
        &pool,
        &actor,
        &admin.catalogue,
        draft("Configurer", RoleScope::Global, &["admin.configure"]),
        now(),
    )
    .await
    .err();
    let faculty = roles::assign(
        &pool,
        &actor,
        &admin.catalogue,
        global(student, &role(&pool, "faculty").await?),
        now(),
    )
    .await
    .err();
    let chat_helper = roles::create_role(
        &pool,
        &actor,
        &admin.catalogue,
        draft("Chat helper", RoleScope::Global, &["chat.use"]),
        now(),
    )
    .await;

    assert!(
        matches!(configurer, Some(RoleError::Escalation)),
        "{configurer:?}"
    );
    assert!(
        matches!(faculty, Some(RoleError::Escalation)),
        "{faculty:?}"
    );
    assert!(chat_helper.is_ok(), "{chat_helper:?}");
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn directory_sync_replaces_only_directory_assignments(pool: PgPool) -> TestResult {
    let admin = Admin::new(&pool).await?;
    let user = directory_person(&pool, "Fixture Directory").await?;
    sync(&pool, user, &["student"]).await?;
    roles::assign(
        &pool,
        &admin.actor(),
        &admin.catalogue,
        global(user, &role(&pool, "researcher").await?),
        now(),
    )
    .await?;

    sync(&pool, user, &["faculty"]).await?;

    assert_eq!(
        held(&pool, user).await?,
        [
            ("Faculty".to_owned(), RoleSource::Directory),
            ("Researcher".to_owned(), RoleSource::Admin),
        ]
    );
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn directory_sync_keeps_the_last_admin(pool: PgPool) -> TestResult {
    let user = directory_person(&pool, "Fixture Directory Admin").await?;
    sync(&pool, user, &["admin"]).await?;

    sync(&pool, user, &["student"]).await?;

    assert_eq!(
        held(&pool, user).await?,
        [
            ("Admin".to_owned(), RoleSource::Directory),
            ("Student".to_owned(), RoleSource::Directory),
        ]
    );
    let kept = roles::history(&pool, None, 50)
        .await?
        .into_iter()
        .filter(|change| change.action == ChangeAction::KeptLastAdmin)
        .count();
    assert_eq!(kept, 1);
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn every_role_change_writes_one_history_row_with_actor_and_request_id(
    pool: PgPool,
) -> TestResult {
    let admin = Admin::new(&pool).await?;
    let student = person(&pool, "Fixture Student", Persona::Student).await?;
    let helper = roles::create_role(
        &pool,
        &admin.actor(),
        &admin.catalogue,
        draft("Lab helper", RoleScope::Global, &["chat.use"]),
        now(),
    )
    .await?;
    let assignment = roles::assign(
        &pool,
        &admin.actor(),
        &admin.catalogue,
        global(student, &helper),
        now(),
    )
    .await?;
    roles::unassign(
        &pool,
        &admin.actor(),
        &admin.catalogue,
        assignment.id,
        now(),
    )
    .await?;
    roles::edit_role(
        &pool,
        &admin.actor(),
        &admin.catalogue,
        helper.id,
        RoleEdit {
            name: "Chat helper".to_owned(),
            description: "Helps in chat".to_owned(),
            permissions: vec!["chat.use".to_owned(), "releases.view".to_owned()],
        },
        now(),
    )
    .await?;
    roles::delete_role(&pool, &admin.actor(), &admin.catalogue, helper.id, now()).await?;

    let changes: Vec<_> = roles::history(&pool, None, 50)
        .await?
        .into_iter()
        .filter(|change| change.request_id == REQUEST)
        .collect();
    for action in [
        ChangeAction::RoleCreated,
        ChangeAction::Assigned,
        ChangeAction::Unassigned,
        ChangeAction::RoleEdited,
        ChangeAction::RoleDeleted,
    ] {
        assert_eq!(
            changes
                .iter()
                .filter(|change| change.action == action)
                .count(),
            1,
            "{action:?}"
        );
    }
    assert_eq!(changes.len(), 5);
    assert!(
        changes
            .iter()
            .all(|change| change.actor.as_ref().map(|actor| actor.id) == Some(admin.user))
    );
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn role_names_are_unique_ignoring_case(pool: PgPool) -> TestResult {
    let admin = Admin::new(&pool).await?;
    roles::create_role(
        &pool,
        &admin.actor(),
        &admin.catalogue,
        draft("Lab helper", RoleScope::Global, &["chat.use"]),
        now(),
    )
    .await?;

    for name in ["LAB HELPER", "student"] {
        let refused = roles::create_role(
            &pool,
            &admin.actor(),
            &admin.catalogue,
            draft(name, RoleScope::Global, &["chat.use"]),
            now(),
        )
        .await
        .err();

        assert!(
            matches!(refused, Some(RoleError::NameTaken(_))),
            "{name}: {refused:?}"
        );
    }
    Ok(())
}

const BEFORE_PERMISSIONS_NOT_ROLE_NAMES: i64 = 84;

async fn granted(pool: &PgPool, permissions: &[&str]) -> TestResult<Vec<(String, String)>> {
    let permissions: Vec<String> = permissions.iter().map(|name| (*name).to_owned()).collect();
    Ok(sqlx::query_as(
        "SELECT roles.key, role_permissions.permission
         FROM role_permissions JOIN roles ON roles.id = role_permissions.role_id
         WHERE role_permissions.permission = ANY($1)
         ORDER BY role_permissions.permission, roles.key",
    )
    .bind(permissions)
    .fetch_all(pool)
    .await?)
}

fn pairs(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter()
        .map(|(role, permission)| ((*role).to_owned(), (*permission).to_owned()))
        .collect()
}

#[sqlx::test(migrations = false)]
async fn migration_turns_role_name_rules_into_permissions_and_back(pool: PgPool) -> TestResult {
    const NEW: [&str; 3] = [
        "compute.research",
        "compute.research_finetune",
        "people.teach",
    ];
    const SWITCHED: [&str; 2] = ["booking.book_researcher_slice", "kaggle.gpu"];
    studio_db::MIGRATOR.run(&pool).await?;
    studio_db::MIGRATOR
        .undo(&pool, BEFORE_PERMISSIONS_NOT_ROLE_NAMES)
        .await?;
    let before = granted(&pool, &NEW).await?;
    let admin = person(&pool, "Fixture Admin", Persona::Admin).await?;
    sqlx::query(
        "INSERT INTO role_permissions (role_id, permission)
         SELECT id, 'booking.book_researcher_slice' FROM roles WHERE key = 'student'",
    )
    .execute(&pool)
    .await?;
    sqlx::query(
        "INSERT INTO studio_settings (name, value, saved_at, saved_by) VALUES
             ('features.booking', '{\"on\": true, \"policy\": {\"booking.students_see\": false}}', now(), $1),
             ('features.kaggle', '{\"on\": true, \"policy\": {\"kaggle.gpu_runs\": \"researchers\"}}', now(), $1)",
    )
    .bind(admin.as_uuid())
    .execute(&pool)
    .await?;

    studio_db::MIGRATOR.run(&pool).await?;
    let after = granted(&pool, &NEW).await?;
    let switched = granted(&pool, &SWITCHED).await?;
    studio_db::MIGRATOR
        .undo(&pool, BEFORE_PERMISSIONS_NOT_ROLE_NAMES)
        .await?;
    let undone = granted(&pool, &NEW).await?;

    assert_eq!(before, []);
    assert_eq!(
        after,
        pairs(&[
            ("admin", "compute.research"),
            ("faculty", "compute.research"),
            ("researcher", "compute.research"),
            ("researcher", "compute.research_finetune"),
            ("faculty", "people.teach"),
        ])
    );
    assert_eq!(
        switched,
        pairs(&[
            ("researcher", "booking.book_researcher_slice"),
            ("admin", "kaggle.gpu"),
            ("faculty", "kaggle.gpu"),
            ("researcher", "kaggle.gpu"),
        ])
    );
    assert_eq!(undone, []);
    Ok(())
}

use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Json;
use axum::extract::Path;
use axum::http::{Method, StatusCode};
use axum::routing::get;
use serde_json::{Value, json};
use studio_auth::persona::Persona;
use studio_auth::roles::{self, Actor, Assignment, NewAssignment, RoleDraft, RoleScope};
use studio_auth::service;
use studio_auth::user::UserId;
use studio_plugin::{Caller, Catalogue, Permission, Plugin, Routes, Scope};
use time::{Duration, OffsetDateTime};
use tracing::{Dispatch, Event, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use uuid::Uuid;

use crate::support::{Host, TestResult, host, r0_host};

const REVIEW: Permission = Permission::new("grading.review");
const RELEASE: Permission = Permission::new("grading.release");
const REQUEST: &str = "fixture-request-1";

struct Grading;

impl Plugin for Grading {
    fn id(&self) -> &'static str {
        "grading"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[REVIEW, RELEASE]
    }

    fn scoped_permissions(&self) -> &'static [Permission] {
        &[REVIEW]
    }

    fn routes(&self) -> Routes {
        Routes::new()
            .route("/batches/{batch}/review", REVIEW, get(review))
            .route(
                "/release",
                RELEASE,
                get(|| async { StatusCode::NO_CONTENT }),
            )
    }
}

async fn review(caller: Caller, Path(batch): Path<Uuid>) -> Json<Value> {
    Json(json!({ "reaches": caller.holds_on(REVIEW, Scope::Batch(batch)) }))
}

struct Granter {
    caller: Caller,
    catalogue: Catalogue,
}

impl Granter {
    async fn new(host: &Host) -> Result<Self, Box<dyn Error>> {
        host.sign_in(Persona::Admin).await?;
        let admin = user_of(host, Persona::Admin).await?;
        let catalogue = host.registry.catalogue();
        Ok(Self {
            caller: Caller::new(
                studio_plugin::UserId::from_uuid(admin.as_uuid()),
                catalogue.permissions(),
            ),
            catalogue,
        })
    }

    fn actor(&self) -> Actor<'_> {
        Actor {
            caller: &self.caller,
            request_id: REQUEST,
        }
    }

    async fn assign(
        &self,
        host: &Host,
        user: UserId,
        key: &str,
        scope: Option<Scope>,
    ) -> Result<Assignment, Box<dyn Error>> {
        let role = roles::roles(host.pool())
            .await?
            .into_iter()
            .find(|role| role.key.as_str() == key)
            .ok_or("the role is missing")?;
        Ok(roles::assign(
            host.pool(),
            &self.actor(),
            &self.catalogue,
            NewAssignment {
                user,
                role: role.id,
                scope,
                expires_at: Some(OffsetDateTime::now_utc() + Duration::hours(1)),
            },
            OffsetDateTime::now_utc(),
        )
        .await?)
    }
}

async fn user_of(host: &Host, persona: Persona) -> Result<UserId, Box<dyn Error>> {
    let username = format!("fixture.{}", persona.label().to_lowercase());
    Ok(service::local_account(host.pool(), &username)
        .await?
        .ok_or("the fixture account is missing")?)
}

async fn nav(host: &Host, cookie: &str) -> Result<Value, Box<dyn Error>> {
    let answer = host
        .send_as(cookie, Method::GET, "/api/shell/nav", None)
        .await?;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    answer.json()
}

async fn reaches(host: &Host, cookie: &str, batch: Uuid) -> Result<Value, Box<dyn Error>> {
    let answer = host
        .send_as(
            cookie,
            Method::GET,
            &format!("/api/grading/batches/{batch}/review"),
            None,
        )
        .await?;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    Ok(answer.json()?["reaches"].clone())
}

fn home() -> Value {
    json!({ "title": null, "entries": [{ "plugin": "home", "label": "Home", "path": "/" }] })
}

fn ai() -> Value {
    json!({ "title": "AI", "entries": [
        { "plugin": "chat", "label": "Chat", "path": "/chat" },
        { "plugin": "chat", "label": "Models", "path": "/models" },
    ] })
}

fn compute() -> Value {
    json!({ "title": "Compute", "entries": [
        { "plugin": "people", "label": "Request GPU hours", "path": "/gpu-hours" },
    ] })
}

fn about() -> Value {
    json!({ "title": "About", "entries": [
        { "plugin": "releases", "label": "What's built", "path": "/releases" },
    ] })
}

fn gpu_monitoring() -> Value {
    json!({ "plugin": "monitoring", "label": "GPU monitoring", "path": "/admin/monitoring" })
}

#[tokio::test]
async fn person_with_two_roles_sees_the_union_of_nav() -> TestResult {
    let r0 = r0_host().await?;
    let granter = Granter::new(&r0.host).await?;
    let cookie = r0.host.sign_in(Persona::Faculty).await?;
    let faculty = user_of(&r0.host, Persona::Faculty).await?;

    granter.assign(&r0.host, faculty, "admin", None).await?;

    let nav = nav(&r0.host, &cookie).await?;
    assert_eq!(nav["person"]["roles"], json!(["Admin", "Faculty"]));
    assert_eq!(
        nav["sections"],
        json!([
            home(),
            ai(),
            { "title": "Teaching", "entries": [
                { "plugin": "people", "label": "My batches", "path": "/batches" },
                { "plugin": "people", "label": "Endorse GPU hours", "path": "/endorse-hours" },
            ] },
            { "title": "Administration", "entries": [
                gpu_monitoring(),
                { "plugin": "people", "label": "People", "path": "/admin/users" },
                { "plugin": "people", "label": "Batches", "path": "/admin/batches" },
                { "plugin": "people", "label": "Requests", "path": "/admin/requests" },
                { "plugin": "settings", "label": "Features", "path": "/admin/settings/features" },
            ] },
            about(),
        ])
    );
    Ok(())
}

async fn watcher(r0_host: &Host, granter: &Granter) -> Result<(), Box<dyn Error>> {
    roles::create_role(
        r0_host.pool(),
        &granter.actor(),
        &granter.catalogue,
        RoleDraft {
            name: "GPU watcher".to_owned(),
            description: "Keeps an eye on the GPUs.".to_owned(),
            scope: RoleScope::Global,
            permissions: vec!["monitoring.view".to_owned()],
        },
        OffsetDateTime::now_utc(),
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn custom_role_takes_effect_on_next_request() -> TestResult {
    let r0 = r0_host().await?;
    let granter = Granter::new(&r0.host).await?;
    let cookie = r0.host.sign_in(Persona::Student).await?;
    let student = user_of(&r0.host, Persona::Student).await?;
    watcher(&r0.host, &granter).await?;

    granter
        .assign(&r0.host, student, "gpu_watcher", None)
        .await?;

    let nav = nav(&r0.host, &cookie).await?;
    assert_eq!(nav["person"]["roles"], json!(["GPU watcher", "Student"]));
    assert_eq!(
        nav["sections"],
        json!([
            home(),
            ai(),
            compute(),
            { "title": "Administration", "entries": [gpu_monitoring()] },
            about(),
        ])
    );
    Ok(())
}

#[tokio::test]
async fn removed_assignment_stops_on_next_request() -> TestResult {
    let r0 = r0_host().await?;
    let granter = Granter::new(&r0.host).await?;
    let cookie = r0.host.sign_in(Persona::Student).await?;
    let student = user_of(&r0.host, Persona::Student).await?;
    watcher(&r0.host, &granter).await?;
    let assignment = granter
        .assign(&r0.host, student, "gpu_watcher", None)
        .await?;

    roles::unassign(
        r0.host.pool(),
        &granter.actor(),
        &granter.catalogue,
        assignment.id,
        OffsetDateTime::now_utc(),
    )
    .await?;

    let nav = nav(&r0.host, &cookie).await?;
    assert_eq!(nav["person"]["roles"], json!(["Student"]));
    assert_eq!(nav["sections"], json!([home(), ai(), compute(), about()]));
    Ok(())
}

#[tokio::test]
async fn expired_assignment_grants_nothing() -> TestResult {
    let r0 = r0_host().await?;
    let granter = Granter::new(&r0.host).await?;
    let cookie = r0.host.sign_in(Persona::Student).await?;
    let student = user_of(&r0.host, Persona::Student).await?;
    watcher(&r0.host, &granter).await?;
    let assignment = granter
        .assign(&r0.host, student, "gpu_watcher", None)
        .await?;

    sqlx::query(
        "UPDATE role_assignments SET expires_at = now() - interval '1 minute' WHERE id = $1",
    )
    .bind(assignment.id.as_uuid())
    .execute(r0.host.pool())
    .await?;

    let nav = nav(&r0.host, &cookie).await?;
    assert_eq!(nav["person"]["roles"], json!(["Student"]));
    assert_eq!(nav["sections"], json!([home(), ai(), compute(), about()]));
    Ok(())
}

#[tokio::test]
async fn scoped_assignment_passes_route_guard_but_reaches_only_its_batch() -> TestResult {
    let host = host(vec![Box::new(Grading)]).await?;
    let granter = Granter::new(&host).await?;
    let cookie = host.sign_in(Persona::Student).await?;
    let student = user_of(&host, Persona::Student).await?;
    let (taught, other) = (Uuid::now_v7(), Uuid::now_v7());

    granter
        .assign(
            &host,
            student,
            "teaching_assistant",
            Some(Scope::Batch(taught)),
        )
        .await?;

    assert_eq!(reaches(&host, &cookie, taught).await?, json!(true));
    assert_eq!(reaches(&host, &cookie, other).await?, json!(false));
    Ok(())
}

#[tokio::test]
async fn global_grant_reaches_every_scope() -> TestResult {
    let host = host(vec![Box::new(Grading)]).await?;
    let cookie = host.sign_in(Persona::Admin).await?;

    for batch in [Uuid::now_v7(), Uuid::now_v7()] {
        assert_eq!(reaches(&host, &cookie, batch).await?, json!(true));
    }
    Ok(())
}

#[tokio::test]
async fn scoped_grant_for_unscopable_permission_is_dropped() -> TestResult {
    let host = host(vec![Box::new(Grading)]).await?;
    let granter = Granter::new(&host).await?;
    let cookie = host.sign_in(Persona::Student).await?;
    let student = user_of(&host, Persona::Student).await?;
    let taught = Uuid::now_v7();

    granter
        .assign(&host, student, "batch_teacher", Some(Scope::Batch(taught)))
        .await?;

    let release = host
        .send_as(&cookie, Method::GET, "/api/grading/release", None)
        .await?;
    assert_eq!(release.status, StatusCode::FORBIDDEN, "{}", release.text);
    assert_eq!(reaches(&host, &cookie, taught).await?, json!(true));
    Ok(())
}

#[tokio::test]
async fn unknown_permission_in_database_is_ignored() -> TestResult {
    let r0 = r0_host().await?;
    sqlx::query(
        "INSERT INTO role_permissions (role_id, permission) SELECT id, 'ghost.power' FROM roles WHERE key = 'student'",
    )
    .execute(r0.host.pool())
    .await?;
    let cookie = r0.host.sign_in(Persona::Student).await?;

    let nav = nav(&r0.host, &cookie).await?;

    assert_eq!(nav["sections"], json!([home(), ai(), compute(), about()]));
    Ok(())
}

struct Queries(Arc<AtomicUsize>);

impl<S: Subscriber> Layer<S> for Queries {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        if event.metadata().target() == "sqlx::query" {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
}

#[tokio::test]
async fn one_query_reads_the_callers_roles_and_permissions_per_request() -> TestResult {
    let r0 = r0_host().await?;
    let cookie = r0.host.sign_in(Persona::Faculty).await?;
    let queries = Arc::new(AtomicUsize::new(0));
    let _witness = Dispatch::new(tracing_subscriber::registry());
    let counting =
        Dispatch::new(tracing_subscriber::registry().with(Queries(Arc::clone(&queries))));

    let answer = {
        let _scope = tracing::dispatcher::set_default(&counting);
        tracing::callsite::rebuild_interest_cache();
        r0.host
            .send_as(&cookie, Method::GET, "/api/shell/nav", None)
            .await?
    };

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    assert_eq!(queries.load(Ordering::SeqCst), 1);
    Ok(())
}

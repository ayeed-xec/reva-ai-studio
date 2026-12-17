use std::sync::Arc;

use axum::http::{Method, StatusCode, header};
use serde_json::json;
use sqlx::PgPool;
use studio_auth::http::LOCAL_SIGN_IN_PATH;
use studio_auth::local::NewLocalAccount;
use studio_auth::persona::Persona;
use studio_auth::secret::SecretString;
use studio_auth::service;
use studio_auth::user::UserId;
use studio_db::TestDb;
use studio_messaging::config::MessagingConfig;
use studio_plugin::Clock;
use studio_ports::experiments::AiHelpLevel;
use studio_ports::fakes::ScriptedInference;
use studio_ports::inference::{ModelId, Tier};
use studio_ports::lab_hours::LabHours;
use studio_ports::roster::PersonId;
use studio_server::adapters::Ports;
use studio_server::config::{BlobsConfig, InferenceConfig, MetricsConfig};
use studio_server::lab_hours::TimetableLabHours;
use studio_server::registry;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::{
    Answer, Host, PASSWORD, STUDENT_MODEL, TestResult, answer, host_over, request, tiered_chat_host,
};

const KEYS: &str = "/api/gateway/access-keys";
const MODELS: &str = "/api/gateway/v1/models";
const CHAT: &str = "/api/gateway/v1/chat/completions";

struct Person {
    id: Uuid,
    cookie: String,
}

async fn person(
    host: &Host,
    username: &str,
    role: &str,
) -> Result<Person, Box<dyn std::error::Error>> {
    service::create_local_account(
        host.pool(),
        NewLocalAccount {
            username: username.to_owned(),
            password: SecretString::new(PASSWORD),
            display_name: format!("Fixture {username}"),
            persona: Persona::Student,
        },
        OffsetDateTime::now_utc(),
    )
    .await?;
    sqlx::query(
        "UPDATE role_assignments SET role_id = (SELECT id FROM roles WHERE key = $2) \
         WHERE user_id = (SELECT user_id FROM local_accounts WHERE username = $1)",
    )
    .bind(username)
    .bind(role)
    .execute(host.pool())
    .await?;
    let signed_in = host
        .send(
            Method::POST,
            LOCAL_SIGN_IN_PATH,
            None,
            Some(&json!({ "username": username, "password": PASSWORD })),
        )
        .await?;
    assert_eq!(signed_in.status, StatusCode::NO_CONTENT);
    let cookie = signed_in
        .headers
        .get(header::SET_COOKIE)
        .ok_or("signing in set no cookie")?
        .to_str()?
        .split(';')
        .next()
        .ok_or("the session cookie is empty")?
        .to_owned();
    let me = host
        .send_as(&cookie, Method::GET, "/api/auth/me", None)
        .await?
        .json()?;
    let id = Uuid::parse_str(me["id"].as_str().ok_or("the person has no id")?)?;
    Ok(Person { id, cookie })
}

async fn new_key(
    host: &Host,
    person: &Person,
    name: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let created = host
        .send_as(
            &person.cookie,
            Method::POST,
            KEYS,
            Some(&json!({ "name": name })),
        )
        .await?;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    Ok(created.json()?["secret"]
        .as_str()
        .ok_or("the new key has no secret")?
        .to_owned())
}

async fn with_key(
    host: &Host,
    secret: &str,
    method: Method,
    uri: &str,
    body: Option<&serde_json::Value>,
) -> Result<Answer, Box<dyn std::error::Error>> {
    let mut request = request(method, uri, None, body)?;
    request
        .headers_mut()
        .insert(header::AUTHORIZATION, format!("Bearer {secret}").parse()?);
    answer(&host.app, request).await
}

#[tokio::test]
async fn a_key_reaches_the_gateway_without_a_session_and_nothing_else() -> TestResult {
    let host = tiered_chat_host().await?;
    let student = person(&host, "fixture.keys.student", "student").await?;
    let secret = new_key(&host, &student, "My laptop").await?;

    let models = with_key(&host, &secret, Method::GET, MODELS, None).await?;
    let own_keys = with_key(&host, &secret, Method::GET, KEYS, None).await?;
    let account = with_key(&host, &secret, Method::GET, "/api/auth/me", None).await?;
    let chat_page = with_key(&host, &secret, Method::GET, "/api/chat/conversations", None).await?;
    let wrong = with_key(
        &host,
        "studio-key-not-a-real-key",
        Method::GET,
        MODELS,
        None,
    )
    .await?;
    let nobody = host.send(Method::GET, MODELS, None, None).await?;

    assert_eq!(models.status, StatusCode::OK, "{}", models.text);
    assert_eq!(models.json()?["object"], "list");
    assert_eq!(own_keys.status, StatusCode::UNAUTHORIZED);
    assert_eq!(account.status, StatusCode::UNAUTHORIZED);
    assert_eq!(chat_page.status, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    assert_eq!(nobody.status, StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn people_of_every_role_create_a_key_and_use_it_through_the_host() -> TestResult {
    let host = tiered_chat_host().await?;

    for role in [
        "student",
        "faculty",
        "admin",
        "management",
        "researcher",
        "inference_only",
    ] {
        let holder = person(&host, &format!("fixture.keys.{role}"), role).await?;
        let nav = host
            .send_as(&holder.cookie, Method::GET, "/api/shell/nav", None)
            .await?;
        let secret = new_key(&host, &holder, "opencode").await?;
        let models = with_key(&host, &secret, Method::GET, MODELS, None).await?;
        let model = models.json()?["data"][0]["id"]
            .as_str()
            .ok_or("no model is listed for the key")?
            .to_owned();
        let reply = with_key(
            &host,
            &secret,
            Method::POST,
            CHAT,
            Some(&json!({ "model": model, "messages": [{ "role": "user", "content": "Hello" }] })),
        )
        .await?;

        assert!(
            nav.text.contains("\"path\":\"/access-keys\""),
            "{role} has no Access keys entry: {}",
            nav.text
        );
        assert_eq!(models.status, StatusCode::OK, "{role}: {}", models.text);
        assert_eq!(reply.status, StatusCode::OK, "{role}: {}", reply.text);
    }
    Ok(())
}

#[tokio::test]
async fn disabling_an_account_stops_its_keys_at_once() -> TestResult {
    let host = tiered_chat_host().await?;
    let student = person(&host, "fixture.keys.leaver", "student").await?;
    let other = person(&host, "fixture.keys.stayer", "student").await?;
    let secret = new_key(&host, &student, "My laptop").await?;
    let kept = new_key(&host, &other, "My laptop").await?;
    let before = with_key(&host, &secret, Method::GET, MODELS, None).await?;

    let found = service::set_disabled(
        host.pool(),
        UserId::from_uuid(student.id),
        true,
        OffsetDateTime::now_utc(),
    )
    .await?;
    let after = with_key(&host, &secret, Method::GET, MODELS, None).await?;
    let chat = with_key(
        &host,
        &secret,
        Method::POST,
        CHAT,
        Some(&json!({ "model": "any", "messages": [{ "role": "user", "content": "Hello" }] })),
    )
    .await?;
    let someone_else = with_key(&host, &kept, Method::GET, MODELS, None).await?;

    assert_eq!(before.status, StatusCode::OK, "{}", before.text);
    assert!(found);
    assert_eq!(after.status, StatusCode::UNAUTHORIZED);
    assert_eq!(chat.status, StatusCode::UNAUTHORIZED);
    assert_eq!(someone_else.status, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn a_revoked_key_stops_at_once_and_signing_out_does_not_stop_a_key() -> TestResult {
    let host = tiered_chat_host().await?;
    let student = person(&host, "fixture.keys.student", "student").await?;
    let first = new_key(&host, &student, "First").await?;
    let second = new_key(&host, &student, "Second").await?;
    let listed = host
        .send_as(&student.cookie, Method::GET, KEYS, None)
        .await?
        .json()?;
    let id = listed["keys"]
        .as_array()
        .and_then(|keys| keys.iter().find(|key| key["name"] == "First"))
        .and_then(|key| key["id"].as_str())
        .ok_or("the first key is not listed")?
        .to_owned();

    let revoked = host
        .send_as(
            &student.cookie,
            Method::DELETE,
            &format!("{KEYS}/{id}"),
            None,
        )
        .await?;
    let with_revoked = with_key(&host, &first, Method::GET, MODELS, None).await?;
    let signed_out = host
        .send_as(&student.cookie, Method::POST, "/api/auth/sign-out", None)
        .await?;
    let with_cookie = host
        .send_as(&student.cookie, Method::GET, KEYS, None)
        .await?;
    let with_other = with_key(&host, &second, Method::GET, MODELS, None).await?;

    assert_eq!(revoked.status, StatusCode::NO_CONTENT);
    assert_eq!(with_revoked.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        signed_out.status,
        StatusCode::NO_CONTENT,
        "{}",
        signed_out.text
    );
    assert_eq!(with_cookie.status, StatusCode::UNAUTHORIZED);
    assert_eq!(with_other.status, StatusCode::OK);
    Ok(())
}

struct Timetable {
    cohort: Uuid,
    requested_by: Uuid,
}

impl Timetable {
    async fn new(pool: &PgPool) -> Result<Self, Box<dyn std::error::Error>> {
        let cohort = Uuid::now_v7();
        sqlx::query("INSERT INTO people_cohorts (id, name, year_of_study) VALUES ($1, $2, 2)")
            .bind(cohort)
            .bind(format!("Batch {}", &cohort.simple().to_string()[24..]))
            .execute(pool)
            .await?;
        Ok(Self {
            cohort,
            requested_by: Uuid::now_v7(),
        })
    }

    async fn enrol(&self, pool: &PgPool, user: Uuid) -> Result<(), Box<dyn std::error::Error>> {
        let email = format!("{}@reva.test", user.simple());
        sqlx::query("UPDATE users SET email = $2 WHERE id = $1")
            .bind(user)
            .bind(&email)
            .execute(pool)
            .await?;
        sqlx::query(
            "INSERT INTO people_enrolments (id, cohort_id, roll_number, display_name, email) \
             VALUES ($1, $2, $3, 'Enrolled person', upper($4))",
        )
        .bind(Uuid::now_v7())
        .bind(self.cohort)
        .bind(user.simple().to_string())
        .bind(&email)
        .execute(pool)
        .await?;
        Ok(())
    }

    async fn lab(
        &self,
        pool: &PgPool,
        title: &str,
        state: &str,
        window: (OffsetDateTime, OffsetDateTime),
        helps: &[&str],
    ) -> Result<Uuid, Box<dyn std::error::Error>> {
        self.lab_versions(pool, title, state, window, Some(1), &[(1, true, helps)])
            .await
    }

    async fn lab_versions(
        &self,
        pool: &PgPool,
        title: &str,
        state: &str,
        window: (OffsetDateTime, OffsetDateTime),
        booked: Option<i32>,
        versions: &[(i32, bool, &[&str])],
    ) -> Result<Uuid, Box<dyn std::error::Error>> {
        let lab = Uuid::now_v7();
        let reservation = Uuid::now_v7();
        let mut work = pool.begin().await?;
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(&mut *work)
            .await?;
        for &(number, published, helps) in versions {
            sqlx::query(
                "INSERT INTO labs_versions (lab_id, number, rung, runtime, input_tokens, output_tokens, published_at) \
                 VALUES ($1, $2, 'cpu_only', 'browser', 1, 1, CASE WHEN $3 THEN now() END)",
            )
            .bind(lab)
            .bind(number)
            .bind(published)
            .execute(&mut *work)
            .await?;
            for (position, help) in helps.iter().enumerate() {
                sqlx::query(
                    "INSERT INTO labs_experiments (id, lab_id, lab_version, position, title, aim, instructions, \
                     required_names, device, minutes, ai_help, solution_key, checks_key) \
                     VALUES ($1, $2, $3, $4, 'Step', 'Aim', 'Do it.', '[]', 'cpu', 30, $5::labs_ai_help, 's', 'c')",
                )
                .bind(Uuid::now_v7())
                .bind(lab)
                .bind(number)
                .bind(i32::try_from(position)?)
                .bind(help)
                .execute(&mut *work)
                .await?;
            }
        }
        sqlx::query(
            "INSERT INTO planner_reservations (id, kind, state, cohort_id, title, starts_at, ends_at, \
             requested_by, lab_id, lab_version) \
             VALUES ($1, 'lab', $2::planner_state, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(reservation)
        .bind(state)
        .bind(self.cohort)
        .bind(title)
        .bind(window.0)
        .bind(window.1)
        .bind(self.requested_by)
        .bind(lab)
        .bind(booked)
        .execute(&mut *work)
        .await?;
        work.commit().await?;
        Ok(reservation)
    }

    async fn teach(&self, pool: &PgPool, user: Uuid) -> Result<(), Box<dyn std::error::Error>> {
        assign(pool, user, "batch_teacher", Some(self.cohort)).await
    }
}

async fn assign(
    pool: &PgPool,
    user: Uuid,
    role: &str,
    batch: Option<Uuid>,
) -> Result<(), Box<dyn std::error::Error>> {
    let added = sqlx::query(
        "INSERT INTO role_assignments (id, user_id, role_id, scope, scope_id, source) \
         SELECT gen_random_uuid(), $1, id, (CASE WHEN $3::uuid IS NULL THEN 'global' ELSE 'batch' END)::role_scope, $3, 'admin' \
         FROM roles WHERE key = $2",
    )
    .bind(user)
    .bind(role)
    .bind(batch)
    .execute(pool)
    .await?;
    assert_eq!(added.rows_affected(), 1, "no role {role}");
    Ok(())
}

fn around(now: OffsetDateTime) -> (OffsetDateTime, OffsetDateTime) {
    (now - Duration::minutes(30), now + Duration::minutes(90))
}

#[tokio::test]
async fn the_timetable_finds_the_students_own_running_lab_that_limits_ai_help() -> TestResult {
    let host = tiered_chat_host().await?;
    let pool = host.pool();
    let now = OffsetDateTime::now_utc();
    let student = person(&host, "fixture.hours.student", "student").await?;
    let elsewhere = person(&host, "fixture.hours.elsewhere", "student").await?;
    let timetable = Timetable::new(pool).await?;
    timetable.enrol(pool, student.id).await?;
    let hours = TimetableLabHours::new(pool.clone());
    let asked = |id: Uuid| PersonId::from_uuid(id);

    timetable
        .lab(pool, "Open lab", "confirmed", around(now), &["full"])
        .await?;
    timetable
        .lab(pool, "Asked for only", "requested", around(now), &["off"])
        .await?;
    timetable
        .lab(
            pool,
            "Tomorrow",
            "confirmed",
            around(now + Duration::days(1)),
            &["off"],
        )
        .await?;
    let none_yet = hours.restricted_lab(asked(student.id), now).await?;
    let hinted = timetable
        .lab(
            pool,
            "Regression",
            "confirmed",
            around(now),
            &["full", "hints"],
        )
        .await?;
    let found = hours.restricted_lab(asked(student.id), now).await?;
    let other_student = hours.restricted_lab(asked(elsewhere.id), now).await?;
    let after = hours
        .restricted_lab(asked(student.id), now + Duration::hours(2))
        .await?;

    assert_eq!(none_yet, None);
    let found = found.ok_or("the running lab with hints was not found")?;
    assert_eq!(found.reservation, hinted);
    assert_eq!(found.title, "Regression");
    assert_eq!(found.help, AiHelpLevel::Hints);
    assert_eq!(other_student, None);
    assert_eq!(after, None);

    timetable
        .lab(
            pool,
            "Exam lab",
            "confirmed",
            (now - Duration::minutes(30), now + Duration::minutes(150)),
            &["hints", "off"],
        )
        .await?;
    let strictest = hours.restricted_lab(asked(student.id), now).await?;
    assert_eq!(
        strictest.map(|lab| (lab.title, lab.help)),
        Some(("Exam lab".to_owned(), AiHelpLevel::Off))
    );
    Ok(())
}

#[tokio::test]
async fn the_timetable_skips_people_who_teach_the_batch_even_when_enrolled() -> TestResult {
    let host = tiered_chat_host().await?;
    let pool = host.pool();
    let now = OffsetDateTime::now_utc();
    let teacher = person(&host, "fixture.hours.teacher", "faculty").await?;
    let assistant = person(&host, "fixture.hours.assistant", "student").await?;
    let timetable = Timetable::new(pool).await?;
    let other_batch = Timetable::new(pool).await?;
    for enrolled in [teacher.id, assistant.id] {
        timetable.enrol(pool, enrolled).await?;
    }
    timetable.teach(pool, teacher.id).await?;
    other_batch.teach(pool, assistant.id).await?;
    timetable
        .lab(pool, "Regression", "confirmed", around(now), &["off"])
        .await?;
    let hours = TimetableLabHours::new(pool.clone());

    let for_teacher = hours
        .restricted_lab(PersonId::from_uuid(teacher.id), now)
        .await?;
    let for_assistant = hours
        .restricted_lab(PersonId::from_uuid(assistant.id), now)
        .await?;

    assert_eq!(for_teacher, None);
    assert_eq!(
        for_assistant.map(|lab| lab.title),
        Some("Regression".to_owned())
    );
    Ok(())
}

#[tokio::test]
async fn a_timetabled_lab_without_a_version_uses_the_latest_published_one() -> TestResult {
    let host = tiered_chat_host().await?;
    let pool = host.pool();
    let now = OffsetDateTime::now_utc();
    let student = person(&host, "fixture.hours.versions", "student").await?;
    let timetable = Timetable::new(pool).await?;
    timetable.enrol(pool, student.id).await?;
    let hours = TimetableLabHours::new(pool.clone());
    let asked = PersonId::from_uuid(student.id);

    timetable
        .lab_versions(
            pool,
            "Draft has hints only",
            "confirmed",
            around(now),
            None,
            &[(1, true, &["full"]), (2, false, &["hints"])],
        )
        .await?;
    let unpublished_draft = hours.restricted_lab(asked, now).await?;
    let published = timetable
        .lab_versions(
            pool,
            "Second version is off",
            "confirmed",
            around(now),
            None,
            &[(1, true, &["full"]), (2, true, &["off"])],
        )
        .await?;
    let latest = hours.restricted_lab(asked, now).await?;

    assert_eq!(unpublished_draft, None);
    let latest = latest.ok_or("the lab with no booked version was not found")?;
    assert_eq!(latest.reservation, published);
    assert_eq!(latest.help, AiHelpLevel::Off);
    Ok(())
}

async fn full_studio() -> Result<Host, Box<dyn std::error::Error>> {
    let database = TestDb::new().await?;
    let mut ports = Ports::from_config(
        Some(&InferenceConfig::Fake),
        Some(&MetricsConfig::Fake),
        &BlobsConfig::Fake,
        &MessagingConfig::default(),
        database.db().pool(),
    )?;
    ports.inference = Arc::new(
        ScriptedInference::new()
            .with_chat_model(Tier::Student, ModelId::new(STUDENT_MODEL)?)
            .with_reply(["Hi", " there."]),
    );
    host_over(database, registry::compiled_in(&ports, Vec::new())?)
}

fn hello() -> serde_json::Value {
    json!({ "model": STUDENT_MODEL, "messages": [{ "role": "user", "content": "Hello" }] })
}

#[tokio::test]
async fn the_studio_pauses_the_keys_of_everyone_enrolled_except_those_who_teach_or_plan()
-> TestResult {
    let host = full_studio().await?;
    let pool = host.pool();
    let student = person(&host, "fixture.pause.student", "student").await?;
    let both = person(&host, "fixture.pause.both", "researcher").await?;
    assign(pool, both.id, "student", None).await?;
    let mentor = person(&host, "fixture.pause.mentor", "faculty").await?;
    let planner = person(&host, "fixture.pause.planner", "admin").await?;
    let timetable = Timetable::new(pool).await?;
    for enrolled in [student.id, both.id, mentor.id, planner.id] {
        timetable.enrol(pool, enrolled).await?;
    }
    timetable.teach(pool, mentor.id).await?;
    let mut keys = Vec::new();
    for holder in [&student, &both, &mentor, &planner] {
        keys.push(new_key(&host, holder, "opencode").await?);
    }
    let before = with_key(&host, &keys[0], Method::POST, CHAT, Some(&hello())).await?;

    timetable
        .lab(
            pool,
            "Neural networks",
            "confirmed",
            around(host.clock.now()),
            &["off"],
        )
        .await?;
    let mut replies = Vec::new();
    for key in &keys {
        replies.push(with_key(&host, key, Method::POST, CHAT, Some(&hello())).await?);
    }

    assert_eq!(before.status, StatusCode::OK, "{}", before.text);
    for (who, reply) in ["student", "student and researcher"].iter().zip(&replies) {
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{who}: {}", reply.text);
        assert_eq!(reply.json()?["error"]["code"], "key_paused_in_lab", "{who}");
        assert!(reply.text.contains("Neural networks"), "{}", reply.text);
    }
    for (who, reply) in ["teacher of the batch", "lab planner"]
        .iter()
        .zip(&replies[2..])
    {
        assert_eq!(reply.status, StatusCode::OK, "{who}: {}", reply.text);
    }
    Ok(())
}

async fn usage_of(
    host: &Host,
    user: Uuid,
    expected: usize,
) -> Result<Vec<(Option<Uuid>, String)>, Box<dyn std::error::Error>> {
    let started = std::time::Instant::now();
    loop {
        let rows: Vec<(Option<Uuid>, String)> = sqlx::query_as(
            "SELECT access_key_id, source::text FROM gateway_usage WHERE user_id = $1 ORDER BY created_at, id",
        )
        .bind(user)
        .fetch_all(host.pool())
        .await?;
        if rows.len() >= expected || started.elapsed() > std::time::Duration::from_secs(5) {
            return Ok(rows);
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_session_ignores_a_key_that_is_not_its_own_working_key() -> TestResult {
    let host = tiered_chat_host().await?;
    let ananya = person(&host, "fixture.mixed.ananya", "student").await?;
    let ravi = person(&host, "fixture.mixed.ravi", "student").await?;
    let ravis_key = new_key(&host, &ravi, "Ravi's laptop").await?;
    let old_key = new_key(&host, &ananya, "Old laptop").await?;
    let listed = host
        .send_as(&ananya.cookie, Method::GET, KEYS, None)
        .await?
        .json()?;
    let old_id = listed["keys"][0]["id"]
        .as_str()
        .ok_or("the old key is not listed")?
        .to_owned();
    let revoked = host
        .send_as(
            &ananya.cookie,
            Method::DELETE,
            &format!("{KEYS}/{old_id}"),
            None,
        )
        .await?;

    let mut replies = Vec::new();
    for key in [&ravis_key, &old_key] {
        let mut asked = request(Method::POST, CHAT, None, Some(&hello()))?;
        asked
            .headers_mut()
            .insert(header::COOKIE, ananya.cookie.parse()?);
        asked
            .headers_mut()
            .insert(header::AUTHORIZATION, format!("Bearer {key}").parse()?);
        replies.push(answer(&host.app, asked).await?);
    }
    let rows = usage_of(&host, ananya.id, 2).await?;
    let ravis_usage: i64 = sqlx::query_scalar(
        "SELECT coalesce(sum(d.requests), 0)::bigint FROM gateway_key_usage_daily d \
         JOIN gateway_access_keys k ON k.id = d.access_key_id WHERE k.user_id = $1",
    )
    .bind(ravi.id)
    .fetch_one(host.pool())
    .await?;

    assert!(revoked.status.is_success(), "{}", revoked.text);
    for reply in &replies {
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    }
    assert_eq!(
        rows,
        [
            (None, "playground".to_owned()),
            (None, "playground".to_owned())
        ]
    );
    assert_eq!(ravis_usage, 0);
    Ok(())
}

#[tokio::test]
async fn a_key_stops_when_its_owner_loses_the_model_permission() -> TestResult {
    let host = tiered_chat_host().await?;
    let student = person(&host, "fixture.keys.dropped", "student").await?;
    let secret = new_key(&host, &student, "My laptop").await?;
    let before = with_key(&host, &secret, Method::GET, MODELS, None).await?;

    sqlx::query(
        "DELETE FROM role_permissions USING roles \
         WHERE roles.id = role_permissions.role_id AND roles.key = 'student' \
           AND role_permissions.permission = 'gateway.use'",
    )
    .execute(host.pool())
    .await?;
    let models = with_key(&host, &secret, Method::GET, MODELS, None).await?;
    let chat = with_key(&host, &secret, Method::POST, CHAT, Some(&hello())).await?;

    assert_eq!(before.status, StatusCode::OK, "{}", before.text);
    assert_eq!(models.status, StatusCode::FORBIDDEN, "{}", models.text);
    assert_eq!(chat.status, StatusCode::FORBIDDEN, "{}", chat.text);
    Ok(())
}

#[tokio::test]
async fn an_expired_key_is_refused_through_the_host() -> TestResult {
    let host = tiered_chat_host().await?;
    let student = person(&host, "fixture.keys.short", "student").await?;
    let created = host
        .send_as(
            &student.cookie,
            Method::POST,
            KEYS,
            Some(&json!({ "name": "One day", "lifetime_days": 1 })),
        )
        .await?;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    let secret = created.json()?["secret"]
        .as_str()
        .ok_or("the new key has no secret")?
        .to_owned();
    let before = with_key(&host, &secret, Method::GET, MODELS, None).await?;

    host.clock.advance(Duration::days(1) + Duration::seconds(1));
    let models = with_key(&host, &secret, Method::GET, MODELS, None).await?;
    let chat = with_key(&host, &secret, Method::POST, CHAT, Some(&hello())).await?;

    assert_eq!(before.status, StatusCode::OK, "{}", before.text);
    assert_eq!(models.status, StatusCode::UNAUTHORIZED, "{}", models.text);
    assert_eq!(chat.status, StatusCode::UNAUTHORIZED, "{}", chat.text);
    Ok(())
}

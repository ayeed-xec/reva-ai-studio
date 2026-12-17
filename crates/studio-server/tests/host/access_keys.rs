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
        let lab = Uuid::now_v7();
        let reservation = Uuid::now_v7();
        let mut work = pool.begin().await?;
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(&mut *work)
            .await?;
        for (position, help) in helps.iter().enumerate() {
            sqlx::query(
                "INSERT INTO labs_experiments (id, lab_id, lab_version, position, title, aim, instructions, \
                 required_names, device, minutes, ai_help, solution_key, checks_key) \
                 VALUES ($1, $2, 1, $3, 'Step', 'Aim', 'Do it.', '[]', 'cpu', 30, $4::labs_ai_help, 's', 'c')",
            )
            .bind(Uuid::now_v7())
            .bind(lab)
            .bind(i32::try_from(position)?)
            .bind(help)
            .execute(&mut *work)
            .await?;
        }
        sqlx::query(
            "INSERT INTO planner_reservations (id, kind, state, cohort_id, title, starts_at, ends_at, \
             requested_by, lab_id, lab_version) \
             VALUES ($1, 'lab', $2::planner_state, $3, $4, $5, $6, $7, $8, 1)",
        )
        .bind(reservation)
        .bind(state)
        .bind(self.cohort)
        .bind(title)
        .bind(window.0)
        .bind(window.1)
        .bind(self.requested_by)
        .bind(lab)
        .execute(&mut *work)
        .await?;
        work.commit().await?;
        Ok(reservation)
    }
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
async fn the_studio_pauses_a_students_key_during_their_restricted_lab_but_not_a_mentors()
-> TestResult {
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
    let host = host_over(database, registry::compiled_in(&ports, Vec::new())?)?;
    let pool = host.pool();
    let student = person(&host, "fixture.pause.student", "student").await?;
    let mentor = person(&host, "fixture.pause.mentor", "faculty").await?;
    let timetable = Timetable::new(pool).await?;
    timetable.enrol(pool, student.id).await?;
    timetable.enrol(pool, mentor.id).await?;
    let student_key = new_key(&host, &student, "opencode").await?;
    let mentor_key = new_key(&host, &mentor, "opencode").await?;
    let ask =
        json!({ "model": STUDENT_MODEL, "messages": [{ "role": "user", "content": "Hello" }] });
    let before = with_key(&host, &student_key, Method::POST, CHAT, Some(&ask)).await?;

    timetable
        .lab(
            pool,
            "Neural networks",
            "confirmed",
            around(host.clock.now()),
            &["off"],
        )
        .await?;
    let paused = with_key(&host, &student_key, Method::POST, CHAT, Some(&ask)).await?;
    let mentor_reply = with_key(&host, &mentor_key, Method::POST, CHAT, Some(&ask)).await?;

    assert_eq!(before.status, StatusCode::OK, "{}", before.text);
    assert_eq!(paused.status, StatusCode::FORBIDDEN, "{}", paused.text);
    assert_eq!(paused.json()?["error"]["code"], "key_paused_in_lab");
    assert!(paused.text.contains("Neural networks"), "{}", paused.text);
    assert_eq!(mentor_reply.status, StatusCode::OK, "{}", mentor_reply.text);
    Ok(())
}

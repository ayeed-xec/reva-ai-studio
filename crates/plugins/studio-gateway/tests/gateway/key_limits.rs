use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_plugin::{Caller, Clock};
use studio_ports::experiments::AiHelpLevel;
use studio_ports::fakes::InMemoryLabHours;
use studio_ports::inference::{ModelId, Tier};
use studio_ports::lab_hours::{LabHoursError, RestrictedLab};
use studio_ports::roster::PersonId;
use time::{Duration, UtcOffset};
use uuid::Uuid;

use crate::support::{
    Failure, Lab, Reply, TestResult, admin, backend, lab, lab_with_lab_hours, question, words,
};

const CHAT: &str = "/api/gateway/v1/chat/completions";
const EMBEDDINGS: &str = "/api/gateway/v1/embeddings";
const EMBEDDER: &str = "bge-small-en-v1.5";
const SETTINGS: &str = "/api/gateway/access-keys/settings";
const KEYS: &str = "/api/gateway/access-keys";

async fn rules(lab: &Lab, change: impl FnOnce(&mut Value)) -> Result<(), Failure> {
    let admin = admin();
    let mut settings = lab
        .call(&admin, Method::GET, SETTINGS, None)
        .await?
        .json()?;
    change(&mut settings);
    let saved = lab
        .call(&admin, Method::PUT, SETTINGS, Some(&settings))
        .await?;
    if saved.status != StatusCode::OK {
        return Err(format!("the key rules were refused: {}", saved.text).into());
    }
    Ok(())
}

async fn ask(lab: &Lab, secret: &str) -> Result<Reply, Failure> {
    lab.with_key(secret, Method::POST, CHAT, Some(&question("Hi")))
        .await
}

fn code(reply: &Reply) -> Result<String, Failure> {
    Ok(reply.json()?["error"]["code"]
        .as_str()
        .unwrap_or_default()
        .to_owned())
}

fn message(reply: &Reply) -> Result<String, Failure> {
    Ok(reply.json()?["error"]["message"]
        .as_str()
        .unwrap_or_default()
        .to_owned())
}

fn retry_after(reply: &Reply) -> Result<u64, Failure> {
    Ok(reply
        .header("retry-after")
        .ok_or("no Retry-After header")?
        .parse()?)
}

async fn spent_today(lab: &Lab, caller: &Caller, tokens: i64) -> Result<(), Failure> {
    let day = lab
        .clock
        .now()
        .to_offset(UtcOffset::from_hms(5, 30, 0)?)
        .date();
    let keys = lab.call(caller, Method::GET, KEYS, None).await?.json()?;
    let key = keys["keys"][0]["id"]
        .as_str()
        .ok_or("the person holds no key")?
        .parse::<Uuid>()?;
    sqlx::query(
        "INSERT INTO gateway_key_usage_daily (access_key_id, day, requests, input_tokens, output_tokens)
         VALUES ($1, $2, 1, $3, 0)",
    )
    .bind(key)
    .bind(day)
    .bind(tokens)
    .execute(lab.pool())
    .await?;
    Ok(())
}

fn restricted(lab: &Lab, title: &str, help: AiHelpLevel) -> RestrictedLab {
    let now = lab.clock.now();
    RestrictedLab {
        reservation: Uuid::now_v7(),
        title: title.to_owned(),
        starts_at: now - Duration::minutes(30),
        ends_at: now + Duration::minutes(90),
        help,
    }
}

async fn also_student(lab: &Lab, caller: &Caller) -> Result<(), Failure> {
    sqlx::query(
        "INSERT INTO role_assignments (id, user_id, role_id, scope, source)
         SELECT gen_random_uuid(), $1, id, 'global', 'system' FROM roles WHERE key = 'student'",
    )
    .bind(caller.user().as_uuid())
    .execute(lab.pool())
    .await?;
    Ok(())
}

fn person(caller: &Caller) -> PersonId {
    PersonId::from_uuid(caller.user().as_uuid())
}

#[tokio::test]
async fn a_key_over_its_requests_a_minute_is_refused_with_when_to_try_again() -> TestResult {
    let lab = lab(backend()?.with_reply(words(3))).await?;
    rules(&lab, |settings| settings["requests_per_minute"] = json!(2)).await?;
    let ananya = lab.person_in("student", None, &[]).await?;
    let laptop = lab.key_secret(&ananya).await?;
    let editor = lab.key_secret(&ananya).await?;

    let first = ask(&lab, &laptop).await?;
    let second = ask(&lab, &laptop).await?;
    let third = ask(&lab, &laptop).await?;
    let other_key = ask(&lab, &editor).await?;

    assert_eq!(first.status, StatusCode::OK, "{}", first.text);
    assert_eq!(second.status, StatusCode::OK, "{}", second.text);
    assert_eq!(
        third.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        third.text
    );
    assert_eq!(code(&third)?, "key_rate_limited");
    assert_eq!(third.json()?["error"]["type"], "rate_limit_error");
    assert!(
        message(&third)?.starts_with(
            "This access key has sent 2 requests in the last minute, the most each key may send. Try again in "
        ),
        "{}",
        third.text
    );
    let wait = retry_after(&third)?;
    assert!((1..=61).contains(&wait), "Retry-After was {wait}");
    assert_eq!(other_key.status, StatusCode::OK, "{}", other_key.text);
    Ok(())
}

#[tokio::test]
async fn a_request_with_the_session_is_not_held_to_the_key_rate() -> TestResult {
    let lab = lab(backend()?.with_reply(words(3))).await?;
    rules(&lab, |settings| settings["requests_per_minute"] = json!(1)).await?;
    let ananya = lab.person_in("student", None, &[]).await?;
    let secret = lab.key_secret(&ananya).await?;

    let with_key = ask(&lab, &secret).await?;
    let in_the_studio = lab.ask(&ananya, &question("Hi"), None).await?;
    let again_in_the_studio = lab.ask(&ananya, &question("Hi"), None).await?;

    assert_eq!(with_key.status, StatusCode::OK, "{}", with_key.text);
    assert_eq!(
        in_the_studio.status,
        StatusCode::OK,
        "{}",
        in_the_studio.text
    );
    assert_eq!(
        again_in_the_studio.status,
        StatusCode::OK,
        "{}",
        again_in_the_studio.text
    );
    Ok(())
}

#[tokio::test]
async fn a_role_that_spent_its_daily_key_tokens_is_refused_until_midnight() -> TestResult {
    let lab = lab(backend()?.with_reply(words(3))).await?;
    rules(&lab, |settings| {
        settings["role_budgets"] = json!([{ "role": "student", "daily_tokens": 5_000 }]);
    })
    .await?;
    let ananya = lab.person_in("student", None, &[]).await?;
    let faculty = lab.person_in("faculty", None, &[]).await?;
    let secret = lab.key_secret(&ananya).await?;
    let faculty_key = lab.key_secret(&faculty).await?;
    spent_today(&lab, &ananya, 5_000).await?;
    spent_today(&lab, &faculty, 5_000).await?;

    let refused = ask(&lab, &secret).await?;
    let faculty_answer = ask(&lab, &faculty_key).await?;
    let in_the_studio = lab.ask(&ananya, &question("Hi"), None).await?;

    assert_eq!(
        refused.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        refused.text
    );
    assert_eq!(code(&refused)?, "key_budget_exhausted");
    let said = message(&refused)?;
    assert!(
        said.starts_with(
            "Your access keys have used 5,000 of the 5,000 tokens a day people with the Student role may use through access keys"
        ),
        "{said}"
    );
    assert!(said.contains("midnight India time"), "{said}");
    let now = lab.clock.now();
    let midnight = (now
        .to_offset(UtcOffset::from_hms(5, 30, 0)?)
        .date()
        .next_day())
    .ok_or("no next day")?
    .midnight()
    .assume_offset(UtcOffset::from_hms(5, 30, 0)?);
    let until_midnight = u64::try_from((midnight - now).whole_seconds())?;
    assert_eq!(retry_after(&refused)?, until_midnight + 1);
    assert_eq!(
        faculty_answer.status,
        StatusCode::OK,
        "{}",
        faculty_answer.text
    );
    assert_eq!(
        in_the_studio.status,
        StatusCode::OK,
        "{}",
        in_the_studio.text
    );
    Ok(())
}

#[tokio::test]
async fn an_answer_is_cut_to_the_tokens_left_in_the_role_budget() -> TestResult {
    let lab = lab(backend()?.with_reply(words(3))).await?;
    rules(&lab, |settings| {
        settings["role_budgets"] = json!([{ "role": "student", "daily_tokens": 5_000 }]);
    })
    .await?;
    let ananya = lab.person_in("student", None, &[]).await?;
    let secret = lab.key_secret(&ananya).await?;
    spent_today(&lab, &ananya, 4_900).await?;
    lab.configure(|settings| {
        settings["playground_caps"]["completion_tokens"] = json!(1_000);
    })
    .await?;

    let answer = lab
        .with_key(
            &secret,
            Method::POST,
            CHAT,
            Some(&json!({
                "model": crate::support::MODEL,
                "messages": [{ "role": "user", "content": "Hi" }],
                "max_tokens": 1_000,
            })),
        )
        .await?;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    let rows = lab.usage_rows(1).await?;
    let granted = rows
        .last()
        .map(|row| row.granted_completion_tokens)
        .unwrap_or_default();
    assert!(granted > 0 && granted < 100, "granted {granted}");
    Ok(())
}

#[tokio::test]
async fn a_students_keys_pause_inside_their_restricted_lab_and_work_again_after_it() -> TestResult {
    let hours = Arc::new(InMemoryLabHours::new());
    let lab = lab_with_lab_hours(
        backend()?
            .with_reply(words(3))
            .with_embedding_model(Tier::Student, ModelId::new(EMBEDDER)?),
        hours.clone(),
    )
    .await?;
    let ananya = lab.person_in("student", None, &[]).await?;
    let secret = lab.key_secret(&ananya).await?;
    let running = restricted(&lab, "Linear regression", AiHelpLevel::Hints);
    let ends_at = running.ends_at;
    hours.hold(person(&ananya), running);

    let paused = ask(&lab, &secret).await?;
    let embeddings = lab
        .with_key(
            &secret,
            Method::POST,
            EMBEDDINGS,
            Some(&json!({ "model": EMBEDDER, "input": ["a tensor"] })),
        )
        .await?;
    let in_the_studio = lab.ask(&ananya, &question("Hi"), None).await?;
    lab.clock.advance(Duration::minutes(91));
    let after = ask(&lab, &secret).await?;

    assert_eq!(paused.status, StatusCode::FORBIDDEN, "{}", paused.text);
    assert_eq!(code(&paused)?, "key_paused_in_lab");
    let local = ends_at.to_offset(UtcOffset::from_hms(5, 30, 0)?);
    assert_eq!(
        message(&paused)?,
        format!(
            "Your access keys are paused while your lab \"Linear regression\" is running, because it allows only hints or no AI help. Use the AI help inside the lab instead. Your keys work again when the lab ends at {:02}:{:02} India time.",
            local.hour(),
            local.minute()
        )
    );
    assert_eq!(
        embeddings.status,
        StatusCode::FORBIDDEN,
        "{}",
        embeddings.text
    );
    assert_eq!(code(&embeddings)?, "key_paused_in_lab");
    assert_eq!(
        in_the_studio.status,
        StatusCode::OK,
        "{}",
        in_the_studio.text
    );
    assert_eq!(after.status, StatusCode::OK, "{}", after.text);
    Ok(())
}

#[tokio::test]
async fn the_timetable_decides_whose_keys_pause_whatever_their_global_roles() -> TestResult {
    let hours = Arc::new(InMemoryLabHours::new());
    let lab = lab_with_lab_hours(backend()?.with_reply(words(3)), hours.clone()).await?;
    let both = lab.person_in("researcher", None, &[]).await?;
    also_student(&lab, &both).await?;
    let mut people = vec![("student and researcher", both)];
    for role in ["faculty", "management", "researcher", "inference_only"] {
        people.push((role, lab.person_in(role, None, &[]).await?));
    }
    for (who, enrolled) in people {
        let secret = lab.key_secret(&enrolled).await?;
        hours.hold(
            person(&enrolled),
            restricted(&lab, "Neural networks", AiHelpLevel::Off),
        );

        let answer = ask(&lab, &secret).await?;

        assert_eq!(
            answer.status,
            StatusCode::FORBIDDEN,
            "{who}: {}",
            answer.text
        );
        assert_eq!(code(&answer)?, "key_paused_in_lab", "{who}");
    }
    Ok(())
}

#[tokio::test]
async fn when_the_labs_cannot_be_checked_student_keys_wait_and_other_roles_carry_on() -> TestResult
{
    let hours = Arc::new(InMemoryLabHours::new());
    let lab = lab_with_lab_hours(backend()?.with_reply(words(3)), hours.clone()).await?;
    let ananya = lab.person_in("student", None, &[]).await?;
    let faculty = lab.person_in("faculty", None, &[]).await?;
    let admin = lab.person_in("admin", None, &[]).await?;
    let student_key = lab.key_secret(&ananya).await?;
    let faculty_key = lab.key_secret(&faculty).await?;
    let admin_key = lab.key_secret(&admin).await?;
    hours
        .faults()
        .fail_every_call(LabHoursError::Unavailable("database restarting".to_owned()));

    let student_answer = ask(&lab, &student_key).await?;
    let faculty_answer = ask(&lab, &faculty_key).await?;
    let admin_answer = ask(&lab, &admin_key).await?;
    let in_the_studio = lab.ask(&ananya, &question("Hi"), None).await?;

    assert_eq!(
        student_answer.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        student_answer.text
    );
    assert_eq!(code(&student_answer)?, "labs_unavailable");
    assert_eq!(
        message(&student_answer)?,
        "Your labs could not be checked right now. Try again in a minute."
    );
    assert_eq!(
        faculty_answer.status,
        StatusCode::OK,
        "{}",
        faculty_answer.text
    );
    assert_eq!(admin_answer.status, StatusCode::OK, "{}", admin_answer.text);
    assert_eq!(
        in_the_studio.status,
        StatusCode::OK,
        "{}",
        in_the_studio.text
    );
    Ok(())
}

#[tokio::test]
async fn a_request_over_the_key_rate_writes_no_usage() -> TestResult {
    let lab = lab(backend()?.with_reply(words(3))).await?;
    rules(&lab, |settings| settings["requests_per_minute"] = json!(1)).await?;
    let ananya = lab.person_in("student", None, &[]).await?;
    let secret = lab.key_secret(&ananya).await?;
    let first = ask(&lab, &secret).await?;
    lab.settled(ananya.user().as_uuid(), 1).await?;

    let refused = ask(&lab, &secret).await?;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM gateway_usage")
        .fetch_one(lab.pool())
        .await?;
    let counted: (i64, i64) = sqlx::query_as(
        "SELECT coalesce(sum(requests), 0)::bigint, coalesce(sum(refused), 0)::bigint
         FROM gateway_key_usage_daily",
    )
    .fetch_one(lab.pool())
    .await?;

    assert_eq!(first.status, StatusCode::OK, "{}", first.text);
    assert_eq!(
        refused.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        refused.text
    );
    assert_eq!(code(&refused)?, "key_rate_limited");
    assert!(retry_after(&refused)? >= 1);
    assert_eq!(rows, 1);
    assert_eq!(counted, (1, 0));
    Ok(())
}

#[tokio::test]
async fn an_administrator_can_let_student_keys_work_during_restricted_labs() -> TestResult {
    let hours = Arc::new(InMemoryLabHours::new());
    let lab = lab_with_lab_hours(backend()?.with_reply(words(3)), hours.clone()).await?;
    let ananya = lab.person_in("student", None, &[]).await?;
    let secret = lab.key_secret(&ananya).await?;
    hours.hold(
        person(&ananya),
        restricted(&lab, "Neural networks", AiHelpLevel::Off),
    );
    let paused = ask(&lab, &secret).await?;

    rules(&lab, |settings| {
        settings["pause_in_restricted_labs"] = json!(false);
    })
    .await?;
    let answer = ask(&lab, &secret).await?;

    assert_eq!(paused.status, StatusCode::FORBIDDEN, "{}", paused.text);
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    Ok(())
}

#[tokio::test]
async fn key_requests_queue_behind_class_labs_unless_lab_priority_is_off() -> TestResult {
    let lab = lab(backend()?.with_reply(words(3))).await?;
    let ananya = lab.person_in("student", None, &[]).await?;
    let secret = lab.key_secret(&ananya).await?;

    let first = ask(&lab, &secret).await?;
    lab.usage_rows(1).await?;
    rules(&lab, |settings| settings["lab_priority"] = json!(false)).await?;
    let second = ask(&lab, &secret).await?;
    let rows = lab.usage_rows(2).await?;

    assert_eq!(first.status, StatusCode::OK, "{}", first.text);
    assert_eq!(second.status, StatusCode::OK, "{}", second.text);
    let priorities: Vec<&str> = rows.iter().map(|row| row.priority.as_str()).collect();
    assert_eq!(priorities, ["playground", "graded_work"]);
    Ok(())
}

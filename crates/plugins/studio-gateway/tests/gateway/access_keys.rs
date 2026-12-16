use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_plugin::Clock;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use crate::support::{TestResult, admin, backend, lab, question, student, words};

const CHAT: &str = "/api/gateway/v1/chat/completions";
const MODELS: &str = "/api/gateway/v1/models";
const KEYS: &str = "/api/gateway/access-keys";

#[tokio::test]
async fn a_new_key_shows_its_secret_once_and_lasts_the_chosen_days() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = student();

    let created = lab.create_key(&ananya, "My laptop", 30).await?;
    let listed = lab.call(&ananya, Method::GET, KEYS, None).await?;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    let key = created.json()?;
    assert!(
        key["secret"]
            .as_str()
            .is_some_and(|secret| secret.starts_with("studio-key-"))
    );
    let expires = OffsetDateTime::parse(key["expires_at"].as_str().unwrap_or_default(), &Rfc3339)?;
    assert_eq!(expires, lab.clock.now() + Duration::days(30));
    let keys = listed.json()?["keys"].clone();
    assert_eq!(keys.as_array().map(Vec::len), Some(1));
    assert_eq!(keys[0]["name"], "My laptop");
    assert_eq!(keys[0]["last_used_at"], json!(null));
    assert_eq!(keys[0].get("secret"), None);
    Ok(())
}

#[tokio::test]
async fn a_person_holds_at_most_five_active_keys() -> TestResult {
    let lab = lab(backend()?).await?;
    let (ananya, ravi) = (student(), student());
    for number in 1..=5 {
        let created = lab
            .create_key(&ananya, &format!("Key {number}"), 90)
            .await?;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    }

    let sixth = lab.create_key(&ananya, "Key 6", 90).await?;
    let someone_else = lab.create_key(&ravi, "Key 1", 90).await?;

    assert_eq!(sixth.status, StatusCode::CONFLICT, "{}", sixth.text);
    assert_eq!(sixth.json()?["code"], "too_many_access_keys");
    assert_eq!(someone_else.status, StatusCode::CREATED);
    Ok(())
}

#[tokio::test]
async fn revoking_a_key_frees_a_place_under_the_limit() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = student();
    let first = lab.create_key(&ananya, "Key 1", 90).await?.json()?["id"].clone();
    for number in 2..=5 {
        lab.create_key(&ananya, &format!("Key {number}"), 90)
            .await?;
    }

    let revoked = lab
        .call(
            &ananya,
            Method::DELETE,
            &format!("{KEYS}/{}", first.as_str().unwrap_or_default()),
            None,
        )
        .await?;
    let sixth = lab.create_key(&ananya, "Key 6", 90).await?;

    assert_eq!(revoked.status, StatusCode::NO_CONTENT);
    assert_eq!(sixth.status, StatusCode::CREATED, "{}", sixth.text);
    Ok(())
}

#[tokio::test]
async fn a_key_needs_a_name_and_one_of_the_three_lifetimes() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = student();

    let unnamed = lab.create_key(&ananya, "   ", 90).await?;
    let odd_lifetime = lab.create_key(&ananya, "My laptop", 365).await?;

    assert_eq!(unnamed.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unnamed.json()?["code"], "invalid_key_name");
    assert!(odd_lifetime.status.is_client_error());
    Ok(())
}

#[tokio::test]
async fn a_call_with_a_key_runs_as_the_person_with_their_own_limits() -> TestResult {
    let lab = lab(backend()?.with_reply(words(400))).await?;
    let ananya = lab.enrolled_student().await?;
    lab.call(
        &admin(),
        Method::PUT,
        &format!("/api/gateway/people/{}", ananya.user().as_uuid()),
        Some(&json!({
            "caps": { "prompt_tokens": 2048, "completion_tokens": 40 },
            "reason": "Exam adjustment approved by the department"
        })),
    )
    .await?;
    let secret = lab.key_secret(&ananya).await?;

    let reply = lab
        .with_key(&secret, Method::POST, CHAT, Some(&question("Hi")))
        .await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    assert_eq!(reply.header("x-studio-max-tokens"), Some("40"));
    let rows = lab.usage_rows(1).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].user_id, ananya.user().as_uuid());
    assert_eq!(rows[0].lab_id, None);
    assert_eq!(rows[0].priority, "playground");
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE actor_id = $1 AND path = $2")
            .bind(ananya.user().as_uuid())
            .bind(CHAT)
            .fetch_one(lab.state.db.pool())
            .await?;
    assert_eq!(audited, 1);
    Ok(())
}

#[tokio::test]
async fn using_a_key_records_when_it_was_last_used() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = lab.enrolled_student().await?;
    let secret = lab.key_secret(&ananya).await?;
    lab.clock.advance(Duration::hours(5));
    let used_at = lab.clock.now();

    lab.with_key(&secret, Method::GET, MODELS, None).await?;
    let listed = lab.call(&ananya, Method::GET, KEYS, None).await?;

    let last_used = listed.json()?["keys"][0]["last_used_at"].clone();
    assert_eq!(
        OffsetDateTime::parse(last_used.as_str().unwrap_or_default(), &Rfc3339)?,
        used_at
    );
    Ok(())
}

#[tokio::test]
async fn a_revoked_key_is_refused_at_once() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = lab.enrolled_student().await?;
    let created = lab.create_key(&ananya, "My laptop", 90).await?.json()?;
    let secret = created["secret"].as_str().unwrap_or_default().to_owned();
    let before = lab
        .with_key(&secret, Method::POST, CHAT, Some(&question("Hi")))
        .await?;

    lab.call(
        &ananya,
        Method::DELETE,
        &format!("{KEYS}/{}", created["id"].as_str().unwrap_or_default()),
        None,
    )
    .await?;
    let after = lab
        .with_key(&secret, Method::POST, CHAT, Some(&question("Hi")))
        .await?;

    assert_eq!(before.status, StatusCode::OK, "{}", before.text);
    assert_eq!(after.status, StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn an_expired_key_is_refused_and_no_longer_listed() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = lab.enrolled_student().await?;
    let secret = lab.key_secret(&ananya).await?;

    lab.clock.advance(Duration::days(90));
    let call = lab.with_key(&secret, Method::GET, MODELS, None).await?;
    let listed = lab.call(&ananya, Method::GET, KEYS, None).await?;

    assert_eq!(call.status, StatusCode::UNAUTHORIZED);
    assert_eq!(listed.json()?["keys"].as_array().map(Vec::len), Some(0));
    Ok(())
}

#[tokio::test]
async fn a_key_opens_nothing_but_the_model_endpoint() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = lab.enrolled_student().await?;
    let secret = lab.key_secret(&ananya).await?;

    let listing = lab.with_key(&secret, Method::GET, KEYS, None).await?;
    let minting = lab
        .with_key(
            &secret,
            Method::POST,
            KEYS,
            Some(&json!({ "name": "Copy", "lifetime_days": 30 })),
        )
        .await?;

    assert_eq!(listing.status, StatusCode::UNAUTHORIZED);
    assert_eq!(minting.status, StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn a_key_of_someone_who_lost_gateway_access_is_refused() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = lab.enrolled_student().await?;
    let secret = lab.key_secret(&ananya).await?;
    sqlx::query("DELETE FROM role_assignments WHERE user_id = $1")
        .bind(ananya.user().as_uuid())
        .execute(lab.state.db.pool())
        .await?;

    let call = lab.with_key(&secret, Method::GET, MODELS, None).await?;

    assert_eq!(call.status, StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn an_admin_sees_who_holds_a_working_key_and_a_student_does_not() -> TestResult {
    let lab = lab(backend()?).await?;
    let (ananya, ravi) = (student(), student());
    lab.create_key(&ananya, "My laptop", 30).await?;
    let gone = lab.create_key(&ravi, "Old laptop", 30).await?.json()?["id"].clone();
    lab.call(
        &ravi,
        Method::DELETE,
        &format!("{KEYS}/{}", gone.as_str().unwrap_or_default()),
        None,
    )
    .await?;

    let holders = lab
        .call(&admin(), Method::GET, &format!("{KEYS}/holders"), None)
        .await?;
    let refused = lab
        .call(&ananya, Method::GET, &format!("{KEYS}/holders"), None)
        .await?;

    assert_eq!(holders.status, StatusCode::OK, "{}", holders.text);
    assert_eq!(holders.json()?["users"], json!([ananya.user()]));
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn disabling_an_account_revokes_its_keys_and_tokens_and_keeps_its_usage() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = lab.enrolled_student().await?;
    let secret = lab.key_secret(&ananya).await?;
    lab.mint(&ananya, "g09-sentiment").await?;
    let before = lab
        .with_key(&secret, Method::POST, CHAT, Some(&question("Hi")))
        .await?;
    assert_eq!(before.status, StatusCode::OK, "{}", before.text);
    lab.usage_rows(1).await?;

    lab.state.publish(&studio_plugin::events::AccountDisabled {
        user: ananya.user(),
    });
    let mut live: i64 = 1;
    for _ in 0..40 {
        live = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM gateway_access_keys WHERE user_id = $1 AND revoked_at IS NULL)
                  + (SELECT count(*) FROM gateway_lab_tokens WHERE user_id = $1 AND revoked_at IS NULL)",
        )
        .bind(ananya.user().as_uuid())
        .fetch_one(lab.pool())
        .await?;
        if live == 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let after = lab
        .with_key(&secret, Method::POST, CHAT, Some(&question("Hi")))
        .await?;

    assert_eq!(live, 0);
    assert_eq!(after.status, StatusCode::UNAUTHORIZED, "{}", after.text);
    assert_eq!(lab.usage_rows(1).await?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn a_disabled_account_is_refused_even_before_its_clean_up_runs() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = lab.enrolled_student().await?;
    let secret = lab.key_secret(&ananya).await?;
    let token = lab.mint(&ananya, "g09-sentiment").await?;
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(ananya.user().as_uuid())
        .execute(lab.pool())
        .await?;

    let with_key = lab
        .with_key(&secret, Method::POST, CHAT, Some(&question("Hi")))
        .await?;
    let with_token = lab
        .send(crate::support::request(
            &ananya,
            Method::POST,
            CHAT,
            Some(&question("Hi")),
            Some(&token),
        )?)
        .await?;

    assert_eq!(
        with_key.status,
        StatusCode::UNAUTHORIZED,
        "{}",
        with_key.text
    );
    assert_ne!(with_token.status, StatusCode::OK, "{}", with_token.text);
    Ok(())
}

#[tokio::test]
async fn the_durable_clean_up_job_revokes_keys_and_tokens() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = lab.enrolled_student().await?;
    lab.key_secret(&ananya).await?;
    lab.mint(&ananya, "g09-sentiment").await?;
    let job = lab
        .jobs
        .iter()
        .find(|job| job.kind() == studio_plugin::events::REVOKE_GATEWAY_ACCESS_JOB)
        .ok_or("no clean-up job")?;

    let ran = job
        .run(
            json!({ "user": ananya.user().as_uuid() }),
            lab.state.clone(),
        )
        .await;

    assert_eq!(ran, Ok(()));
    let live: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM gateway_access_keys WHERE user_id = $1 AND revoked_at IS NULL)
              + (SELECT count(*) FROM gateway_lab_tokens WHERE user_id = $1 AND revoked_at IS NULL)",
    )
    .bind(ananya.user().as_uuid())
    .fetch_one(lab.pool())
    .await?;
    assert_eq!(live, 0);
    Ok(())
}

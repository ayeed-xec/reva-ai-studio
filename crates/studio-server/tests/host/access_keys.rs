use axum::http::{Method, StatusCode, header};
use serde_json::json;
use studio_auth::http::LOCAL_SIGN_IN_PATH;
use studio_auth::local::NewLocalAccount;
use studio_auth::persona::Persona;
use studio_auth::secret::SecretString;
use studio_auth::service;
use studio_auth::user::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::support::{Answer, Host, PASSWORD, TestResult, answer, request, tiered_chat_host};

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

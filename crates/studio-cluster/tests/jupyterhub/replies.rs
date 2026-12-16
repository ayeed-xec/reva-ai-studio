use std::num::NonZeroU32;

use axum::http::Method;
use serde_json::{Value, json};
use studio_auth::secret::SecretString;
use studio_cluster::jupyterhub::{HubSetupError, JupyterHub};
use studio_ports::blobs::BlobKey;
use studio_ports::datasets::{DatasetSlug, MountedDataset};
use studio_ports::notebooks::{
    HubTokenId, HubUserName, NotebookError, NotebookRuntime, ServerSpec, ServerState,
};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::net::TcpListener;
use url::Url;

use super::TestResult;
use super::recorded_hub::{RecordedHub, SERVICE_TOKEN, client_for, reply};

const USER: &str = "r23cs0412";

fn user() -> TestResult<HubUserName> {
    Ok(HubUserName::new(USER)?)
}

fn path(suffix: &str) -> String {
    format!("/jupyter/hub/api/users/{USER}{suffix}")
}

fn record(servers: &Value) -> Value {
    json!({ "name": USER, "servers": servers, "last_activity": null })
}

fn no_server() -> Value {
    record(&json!({}))
}

fn server(ready: bool, pending: Option<&str>) -> Value {
    record(&json!({ "": { "ready": ready, "pending": pending } }))
}

fn lab_spec() -> TestResult<ServerSpec> {
    Ok(ServerSpec {
        bundle: Some(BlobKey::new("labs/transformers-101/v2/bundle.zip")?),
        memory_mib: 2048.try_into()?,
        gpu_gb: None,
        datasets: Vec::new(),
        execution_timeout_seconds: None,
    })
}

fn unavailable_detail(result: Result<impl std::fmt::Debug, NotebookError>) -> String {
    match result {
        Err(NotebookError::Unavailable(detail)) => detail,
        other => format!("expected Unavailable, got {other:?}"),
    }
}

#[tokio::test]
async fn unknown_user_is_reported_by_name() -> TestResult {
    let hub = RecordedHub::start(vec![reply(
        Method::GET,
        path(""),
        404,
        json!({ "status": 404, "message": null }),
    )])
    .await?;
    let state = hub.client()?.server_state(&user()?).await;
    assert_eq!(state, Err(NotebookError::UserNotFound(user()?)));
    Ok(())
}

#[tokio::test]
async fn refused_service_token_is_reported_as_configuration() -> TestResult {
    let hub = RecordedHub::start(vec![reply(
        Method::GET,
        path(""),
        403,
        json!({ "status": 403, "message": "Action is not authorized with current scopes" }),
    )])
    .await?;
    let detail = unavailable_detail(hub.client()?.server_state(&user()?).await);
    assert!(detail.contains("service token"), "{detail}");
    assert!(detail.contains("Action is not authorized"), "{detail}");
    Ok(())
}

#[tokio::test]
async fn unreachable_hub_is_unavailable() -> TestResult {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = Url::parse(&format!("http://{}/jupyter/", listener.local_addr()?))?;
    drop(listener);
    let state = client_for(&url)?.server_state(&user()?).await;
    assert!(
        matches!(state, Err(NotebookError::Unavailable(_))),
        "{state:?}"
    );
    Ok(())
}

#[tokio::test]
async fn service_token_is_sent_with_the_token_scheme() -> TestResult {
    let hub = RecordedHub::start(vec![reply(Method::GET, path(""), 200, no_server())]).await?;
    hub.client()?.server_state(&user()?).await?;
    let received = hub.received().await;
    assert_eq!(
        received[0].authorization.as_deref(),
        Some(format!("token {SERVICE_TOKEN}").as_str())
    );
    Ok(())
}

#[tokio::test]
async fn hub_url_without_trailing_slash_reaches_the_same_api() -> TestResult {
    let hub = RecordedHub::start(vec![reply(Method::GET, path(""), 200, no_server())]).await?;
    let mut url = hub.url.clone();
    url.set_path("/jupyter");
    client_for(&url)?.server_state(&user()?).await?;
    assert_eq!(hub.received().await[0].path, path(""));
    Ok(())
}

#[test]
fn hub_url_that_is_not_http_is_refused() -> TestResult {
    for address in ["mailto:hub@example.org", "file:///srv/jupyterhub/"] {
        let url = Url::parse(address)?;
        let built = JupyterHub::new(
            reqwest::Client::new(),
            &url,
            &SecretString::new(SERVICE_TOKEN),
        );
        assert!(
            matches!(built, Err(HubSetupError::InvalidUrl(_))),
            "{address}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn existing_user_is_accepted() -> TestResult {
    let hub = RecordedHub::start(vec![reply(
        Method::POST,
        path(""),
        409,
        json!({ "status": 409, "message": "User r23cs0412 already exists" }),
    )])
    .await?;
    hub.client()?.ensure_user(&user()?).await?;
    Ok(())
}

#[tokio::test]
async fn start_sends_the_bundle_and_memory_as_user_options() -> TestResult {
    let hub = RecordedHub::start(vec![
        reply(Method::GET, path(""), 200, no_server()),
        reply(Method::POST, path("/server"), 202, Value::Null),
    ])
    .await?;
    let state = hub.client()?.start_server(&user()?, &lab_spec()?).await?;
    assert_eq!(state, ServerState::Starting);
    assert_eq!(
        hub.received().await[1].body,
        json!({ "bundle": "labs/transformers-101/v2/bundle.zip", "memory_mib": 2048 })
    );
    Ok(())
}

#[tokio::test]
async fn start_sends_the_datasets_to_mount_as_user_options() -> TestResult {
    let hub = RecordedHub::start(vec![
        reply(Method::GET, path(""), 200, no_server()),
        reply(Method::POST, path("/server"), 202, Value::Null),
    ])
    .await?;
    let spec = ServerSpec {
        bundle: None,
        memory_mib: 1024.try_into()?,
        gpu_gb: None,
        datasets: vec![MountedDataset {
            slug: DatasetSlug::new("quiz-answers")?,
            folder: "0193a1c4-5b6e-7c00-8d00-0000000000d1/v2".to_owned(),
            version: 2,
        }],
        execution_timeout_seconds: None,
    };
    hub.client()?.start_server(&user()?, &spec).await?;
    assert_eq!(
        hub.received().await[1].body,
        json!({
            "memory_mib": 1024,
            "datasets": [{ "slug": "quiz-answers", "folder": "0193a1c4-5b6e-7c00-8d00-0000000000d1/v2" }]
        })
    );
    Ok(())
}

#[tokio::test]
async fn start_refused_by_the_hub_reports_its_reason() -> TestResult {
    let reason = "memory_mib must be a whole number from 256 to 4096, not 8192";
    let hub = RecordedHub::start(vec![
        reply(Method::GET, path(""), 200, no_server()),
        reply(
            Method::POST,
            path("/server"),
            400,
            json!({ "status": 400, "message": reason }),
        ),
        reply(Method::GET, path(""), 200, no_server()),
    ])
    .await?;
    let state = hub.client()?.start_server(&user()?, &lab_spec()?).await;
    assert_eq!(state, Err(NotebookError::StartFailed(reason.to_owned())));
    Ok(())
}

#[tokio::test]
async fn start_racing_another_start_reports_the_running_server() -> TestResult {
    let hub = RecordedHub::start(vec![
        reply(Method::GET, path(""), 200, no_server()),
        reply(
            Method::POST,
            path("/server"),
            400,
            json!({ "status": 400, "message": "r23cs0412 is already running" }),
        ),
        reply(Method::GET, path(""), 200, server(true, None)),
        reply(Method::GET, path(""), 200, server(true, None)),
    ])
    .await?;
    let state = hub.client()?.start_server(&user()?, &lab_spec()?).await?;
    assert_eq!(state, ServerState::Running);
    Ok(())
}

#[tokio::test]
async fn start_waits_for_a_stopping_server_to_finish() -> TestResult {
    let hub = RecordedHub::start(vec![
        reply(Method::GET, path(""), 200, server(false, Some("stop"))),
        reply(Method::GET, path(""), 200, no_server()),
        reply(Method::POST, path("/server"), 201, Value::Null),
    ])
    .await?;
    let state = hub.client()?.start_server(&user()?, &lab_spec()?).await?;
    assert_eq!(state, ServerState::Running);
    Ok(())
}

#[tokio::test]
async fn spawn_in_progress_reads_as_starting() -> TestResult {
    let hub = RecordedHub::start(vec![reply(
        Method::GET,
        path(""),
        200,
        server(false, Some("spawn")),
    )])
    .await?;
    let state = hub.client()?.server_state(&user()?).await?;
    assert_eq!(state, ServerState::Starting);
    Ok(())
}

#[tokio::test]
async fn stop_waits_until_the_server_is_gone() -> TestResult {
    let hub = RecordedHub::start(vec![
        reply(Method::GET, path(""), 200, server(true, None)),
        reply(Method::DELETE, path("/server"), 202, Value::Null),
        reply(Method::GET, path(""), 200, server(true, Some("stop"))),
        reply(Method::GET, path(""), 200, no_server()),
    ])
    .await?;
    hub.client()?.stop_server(&user()?).await?;
    let methods: Vec<Method> = hub
        .received()
        .await
        .into_iter()
        .map(|call| call.method)
        .collect();
    assert_eq!(
        methods,
        [Method::GET, Method::DELETE, Method::GET, Method::GET]
    );
    Ok(())
}

#[tokio::test]
async fn token_is_limited_to_the_persons_server() -> TestResult {
    let hub = RecordedHub::start(vec![reply(
        Method::POST,
        path("/tokens"),
        201,
        json!({ "id": "a17", "token": "minted-by-hub", "user": USER }),
    )])
    .await?;
    let lifetime = NonZeroU32::new(300).ok_or("zero lifetime")?;
    let token = hub.client()?.issue_token(&user()?, lifetime).await?;
    assert_eq!(token.id, HubTokenId::new("a17"));
    assert_eq!(token.secret.expose(), "minted-by-hub");
    let body = &hub.received().await[0].body;
    assert_eq!(body["expires_in"], 300);
    assert_eq!(body["scopes"], json!(["access:servers!server=r23cs0412/"]));
    Ok(())
}

#[tokio::test]
async fn token_for_unknown_user_is_reported_by_name() -> TestResult {
    let hub = RecordedHub::start(vec![
        reply(
            Method::POST,
            path("/tokens"),
            403,
            json!({ "status": 403, "message": "Service r23cs0412 not found or no permissions to generate tokens" }),
        ),
        reply(Method::GET, path(""), 404, json!({ "status": 404, "message": null })),
    ])
    .await?;
    let lifetime = NonZeroU32::new(300).ok_or("zero lifetime")?;
    let token = hub.client()?.issue_token(&user()?, lifetime).await;
    assert_eq!(token, Err(NotebookError::UserNotFound(user()?)));
    Ok(())
}

#[tokio::test]
async fn revoking_a_token_the_hub_no_longer_holds_succeeds() -> TestResult {
    let hub = RecordedHub::start(vec![
        reply(
            Method::DELETE,
            path("/tokens/a17"),
            404,
            json!({ "status": 404, "message": "No such token a17 for user r23cs0412" }),
        ),
        reply(Method::GET, path(""), 200, no_server()),
    ])
    .await?;
    hub.client()?
        .revoke_token(&user()?, &HubTokenId::new("a17"))
        .await?;
    Ok(())
}

#[tokio::test]
async fn activity_is_read_as_a_point_in_time() -> TestResult {
    let hub = RecordedHub::start(vec![reply(
        Method::GET,
        path(""),
        200,
        json!({ "name": USER, "servers": {}, "last_activity": "2026-12-02T09:30:15.250000Z" }),
    )])
    .await?;
    let activity = hub.client()?.last_activity(&user()?).await?;
    let expected = OffsetDateTime::parse("2026-12-02T15:00:15.25+05:30", &Rfc3339)?;
    assert_eq!(activity, Some(expected));
    Ok(())
}

#[tokio::test]
async fn user_record_without_servers_is_reported_instead_of_read_as_stopped() -> TestResult {
    let hub = RecordedHub::start(vec![reply(
        Method::GET,
        path(""),
        200,
        json!({ "name": USER, "last_activity": null }),
    )])
    .await?;
    let detail = unavailable_detail(hub.client()?.server_state(&user()?).await);
    assert!(detail.contains("servers"), "{detail}");
    Ok(())
}

use std::convert::Infallible;
use std::error::Error;
use std::sync::{Arc, Mutex, PoisonError};

use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{Map, Value, json};
use studio_extension::client::{HostClient, HostError};
use studio_extension::fake_host::FakeHost;
use studio_extension::manifest::Manifest;
use studio_extension::token::{Persona, TokenVerifier};
use studio_extension::webhook::{SIGNATURE_HEADER, TIMESTAMP_HEADER, WebhookReceiver};
use tokio::net::TcpListener;

type TestResult = Result<(), Box<dyn Error>>;

#[derive(Clone)]
struct SeenRequest {
    authorization: Option<String>,
    timestamp: Option<String>,
    signature: Option<String>,
    body: Bytes,
}

#[derive(Clone, Default)]
struct Captured {
    requests: Arc<Mutex<Vec<SeenRequest>>>,
}

fn manifest() -> Result<Manifest, serde_json::Error> {
    serde_json::from_value(json!({
        "protocol": "v1",
        "id": "notes",
        "name": "Notes",
        "version": "1.0.0",
        "base_url": "http://127.0.0.1:1",
        "permissions": ["shell.navigate", "people.list_users"],
        "routes": [
            { "method": "GET", "path": "/notes/{note_id}", "permission": "shell.navigate" },
            { "method": "GET", "path": "/audit", "permission": "admin.view_audit" }
        ],
        "events": [{ "event": "labs.published", "path": "/events" }],
        "schedules": [{ "name": "nightly", "cron": "0 2 * * *", "path": "/schedules/nightly" }]
    }))
}

async fn capturing_extension() -> Result<(String, Captured), Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = format!("http://{}", listener.local_addr()?);
    let captured = Captured::default();
    let store = captured.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let store = store.clone();
            let service = service_fn(move |request: Request<Incoming>| {
                let store = store.clone();
                async move {
                    let header = |name: &str| {
                        request
                            .headers()
                            .get(name)
                            .and_then(|value| value.to_str().ok())
                            .map(str::to_owned)
                    };
                    let authorization = header("authorization");
                    let timestamp = header(TIMESTAMP_HEADER);
                    let signature = header(SIGNATURE_HEADER);
                    let body = request
                        .into_body()
                        .collect()
                        .await
                        .map(http_body_util::Collected::to_bytes)
                        .unwrap_or_default();
                    store
                        .requests
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(SeenRequest {
                            authorization,
                            timestamp,
                            signature,
                            body,
                        });
                    Ok::<_, Infallible>(Response::new(Full::new(Bytes::from_static(b"{}"))))
                }
            });
            tokio::spawn(http1::Builder::new().serve_connection(TokioIo::new(stream), service));
        }
    });
    Ok((address, captured))
}

#[tokio::test]
async fn proxied_request_carries_a_token_the_published_keys_verify() -> TestResult {
    let host = FakeHost::start(manifest()?, 0, Persona::Researcher).await?;
    let (address, captured) = capturing_extension().await?;
    host.set_base_url(&address);
    let response = reqwest::get(format!("{}/api/ext/notes/notes/n1", host.url())).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let authorization = captured
        .requests
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .first()
        .and_then(|request| request.authorization.clone())
        .ok_or("the extension received no authorization header")?;
    let client = HostClient::new(host.url(), host.installation_token())?;
    let verifier = TokenVerifier::new(
        host.url(),
        "notes",
        ["shell.navigate", "people.list_users"],
        &client.get_signing_keys().await?,
    );
    let token = authorization
        .strip_prefix("Bearer ")
        .ok_or("not a bearer token")?;
    let context = verifier.verify(
        token,
        i64::try_from(std::time::UNIX_EPOCH.elapsed()?.as_secs())?,
    )?;
    assert_eq!(context.persona, Persona::Researcher);
    assert_eq!(context.user_id, host.user().id);
    Ok(())
}

#[tokio::test]
async fn host_refuses_unapproved_routes_and_reports_a_down_extension() -> TestResult {
    let host = FakeHost::start(manifest()?, 0, Persona::Student).await?;
    let audit = reqwest::get(format!("{}/api/ext/notes/audit", host.url())).await?;
    assert_eq!(audit.status(), StatusCode::FORBIDDEN);
    let down = reqwest::get(format!("{}/api/ext/notes/notes/n1", host.url())).await?;
    assert_eq!(down.status(), StatusCode::SERVICE_UNAVAILABLE);
    let problem: Value = down.json().await?;
    assert_eq!(problem["code"], "extension_unavailable");
    Ok(())
}

#[tokio::test]
async fn deliveries_are_signed_so_a_receiver_accepts_them() -> TestResult {
    let host = FakeHost::start(manifest()?, 0, Persona::Student).await?;
    let (address, captured) = capturing_extension().await?;
    host.set_base_url(&address);
    let mut data = Map::new();
    data.insert("title".to_owned(), Value::from("Tokenisers"));
    assert_eq!(host.deliver("labs.published", data).await?, StatusCode::OK);
    assert_eq!(host.trigger("nightly").await?, StatusCode::OK);
    let receiver = WebhookReceiver::new(&host.webhook_secret());
    let now = i64::try_from(std::time::UNIX_EPOCH.elapsed()?.as_secs())?;
    let requests = captured
        .requests
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let types: Vec<String> = requests
        .iter()
        .map(|request| {
            receiver
                .verify(
                    request.timestamp.as_deref(),
                    request.signature.as_deref(),
                    &request.body,
                    now,
                )
                .map(|delivery| delivery.event_type)
        })
        .collect::<Result<_, _>>()?;
    assert_eq!(types, ["labs.published", "schedule.nightly"]);
    Ok(())
}

#[tokio::test]
async fn client_reaches_every_host_endpoint() -> TestResult {
    let host = FakeHost::start(manifest()?, 0, Persona::Student).await?;
    let client = HostClient::new(host.url(), host.installation_token())?;
    assert_eq!(client.get_value("count").await?, None);
    assert_eq!(client.put_value("count", json!(3)).await?.value, json!(3));
    assert_eq!(
        client.get_value("count").await?.map(|entry| entry.value),
        Some(json!(3))
    );
    client.delete_value("count").await?;
    assert_eq!(client.get_value("count").await?, None);
    client.publish_event("notes.saved", Map::new()).await?;
    assert_eq!(host.published().len(), 1);
    assert_eq!(
        client.get_user(&host.user().id).await?.display_name,
        "Asha Rao"
    );
    assert_eq!(
        client.get_health().await?.installation_id,
        host.installation_id()
    );
    assert_eq!(client.get_signing_keys().await?.keys.len(), 1);
    let refused = client.publish_event("labs.published", Map::new()).await;
    assert!(
        matches!(refused, Err(HostError::Refused { code, .. }) if code == "event_outside_namespace")
    );
    Ok(())
}

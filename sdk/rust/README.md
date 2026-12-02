# studio-extension

The Rust SDK for [REVA AI Studio extensions](../../spec/plugin-protocol/README.md). It checks the two kinds of signed request the host sends, calls the host API, and gives tests a fake host to run against. It does not choose a web framework for you; the snippets below use axum.

| Item | Does |
|---|---|
| `Settings::from_env()` | Reads `STUDIO_HOST_URL`, `STUDIO_EXTENSION_URL`, `STUDIO_INSTALLATION_TOKEN`, `STUDIO_WEBHOOK_SECRET` and `PORT` |
| `RequestTokenVerifier` | Checks the [request token](../../spec/plugin-protocol/request-token.md) on a forwarded request and returns the `Caller` |
| `DeliveryVerifier` | Checks the [signature](../../spec/plugin-protocol/deliveries.md) of an event or callback delivery and returns the `Delivery` |
| `HostClient` | One method per operation in [host-api.openapi.json](../../spec/plugin-protocol/host-api.openapi.json), generated at build time |
| `FakeHost` | The host API in memory on a local port, plus request tokens and deliveries signed the way the host signs them |

## A route

```rust
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde_json::{json, Value};
use studio_extension::{bearer_token, RequestTokenVerifier};
use time::OffsetDateTime;

async fn summary(verifier: &RequestTokenVerifier, headers: &HeaderMap) -> (StatusCode, Json<Value>) {
    let token = bearer_token(headers).unwrap_or_default();
    match verifier.verify(token, OffsetDateTime::now_utc()).await {
        Err(error) => (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "code": "invalid_request_token", "message": error.to_string() })),
        ),
        Ok(caller) if !caller.holds("lab-feedback.view") => (
            StatusCode::FORBIDDEN,
            Json(json!({ "code": "permission_required", "message": "Viewing feedback needs lab-feedback.view." })),
        ),
        Ok(caller) => (StatusCode::OK, Json(json!({ "request_id": caller.request_id }))),
    }
}
```

Build the verifier once, from a `HostClient`: `RequestTokenVerifier::new(HostClient::new(&settings.host_url, &settings.installation_token)?, "lab-feedback")`. It fetches the host's key set when it first meets a key id, and again for an unknown key id at most every 30 seconds.

## A delivery

```rust
let deliveries = DeliveryVerifier::from_setting(&settings.webhook_secret);
match deliveries.verify(&headers, &body, OffsetDateTime::now_utc()) {
    Ok(delivery) => handle(delivery).await,
    Err(error) => refuse(StatusCode::UNAUTHORIZED, "invalid_delivery", error.to_string()),
}
```

`body` is the raw request body: read it as bytes, check it, and only then parse it. `delivery.id` stays the same across retries, so record it to handle each event once.

## Calling the host

```rust
let host = HostClient::new(&settings.host_url, &settings.installation_token)?;
let entry = host.put_kv_entry("form:lab-1", &KvWrite { value: json!({ "open": true }), if_version: Some(0) }).await?;
```

A refusal arrives as `HostError::Problem { status, code, message }`. Every call times out after 10 seconds.

## Testing against the fake host

```rust
let host = FakeHost::start(Approval {
    extension_id: "lab-feedback".to_owned(),
    version: "1.0.0".to_owned(),
    host_permissions: vec!["kv.read".to_owned(), "kv.write".to_owned()],
    callbacks: Vec::new(),
})
.await?;
let client = HostClient::new(host.url(), host.installation_token())?;
let verifier = RequestTokenVerifier::new(client.clone(), "lab-feedback");
let token = host.request_token(&caller, OffsetDateTime::now_utc())?;
let delivery = host.delivery("labs.lab_published", &data, OffsetDateTime::now_utc())?;
```

Send `token` as `Authorization: Bearer` and `delivery.headers` with `delivery.body` to your own router, and assert on what it answers and on what it stored through `client`. `host.published_events()` lists the events the extension published, and `host.rotate_key()` makes the host sign with a new key.

## Checks

The SDK's tests run every case in [`spec/plugin-protocol/vectors`](../../spec/plugin-protocol/vectors), so it refuses exactly the tokens and deliveries every other SDK refuses:

```bash
cargo test -p studio-extension
```

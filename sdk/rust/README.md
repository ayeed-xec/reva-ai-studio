# REVA AI Studio extensions in Rust

`studio-extension` gives a Rust service what it needs to act as a REVA AI Studio extension: request-token and webhook checks, a client for the host API, and a fake host for local runs. Use it with any web framework. The protocol is in [`spec/plugin-protocol/v1`](../../spec/plugin-protocol/v1/README.md).

## Hello in five minutes

The fake host works with an extension in any language. From the repository root, start it for the Python example and run that example:

```bash
cargo run -p studio-extension --bin studio-fake-host -- examples/python-hello/plugin.json -- python examples/python-hello/hello.py
curl http://127.0.0.1:8790/api/ext/hellopy/greeting
```

(`pip install -e sdk/python` first, so the example can import its SDK.)

## In your extension

```toml
[dependencies]
studio-extension = { path = "../reva-ai-studio/sdk/rust" }
```

### With axum

`studio_extension::extension` does the protocol work for an [axum](https://docs.rs/axum) service, which is how the first-party extensions in [`extensions/`](../../extensions) are built:

```rust
use std::sync::Arc;

use axum::extract::{FromRef, State};
use axum::routing::get;
use axum::Router;
use studio_extension::extension::{Caller, Extension, run};
use studio_extension::page::{document, escape};

#[derive(Clone)]
struct App {
    extension: Arc<Extension>,
}

impl FromRef<App> for Arc<Extension> {
    fn from_ref(app: &App) -> Self {
        Arc::clone(&app.extension)
    }
}

async fn hello(State(app): State<App>, Caller(caller): Caller) -> axum::response::Html<String> {
    let name = app.extension.host().get_user(&caller.user_id).await.map(|user| user.display_name).unwrap_or_default();
    document("Hello", &format!("<h1>Hello, {}</h1>", escape(&name)))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let manifest = serde_json::from_str(include_str!("../plugin.json"))?;
    run(manifest, |extension| Router::new().route("/hello", get(hello)).with_state(App { extension })).await?;
    Ok(())
}
```

- `run` reads `STUDIO_HOST_URL`, `STUDIO_INSTALLATION_TOKEN` and `STUDIO_WEBHOOK_SECRET`, adds `/healthz` and `/plugin.json`, and listens on `127.0.0.1` at the port in `base_url`. Without the credentials it serves only `/plugin.json`, so an administrator can install it by address before it is approved.
- The `Caller` extractor verifies the request token (fetching the host's keys, and fetching them again at most once a minute when a token names a new key), then refuses the request unless the token holds the permission `plugin.json` declares for that method and path.
- `extension.receive(path, &headers, &body, handler)` verifies a webhook or schedule delivery, answers a repeat delivery without running the handler, runs the handler, and marks the delivery handled only when the handler succeeds.
- `routes(&manifest, Some(router))` adds `/healthz` and `/plugin.json` to a router, for tests that serve on a free port with `FakeHost`.
- `studio_extension::page` has `document` (a page with the studio's colours, type and focus styles, no external assets, and the frame bridge that lets its forms and links work inside the shell), `escape` and `message` (a status or alert line). `page::BRIDGE` is the bridge script on its own, for pages you render without `document`.

### Any other framework

Check each proxied request:

```rust
use studio_extension::client::HostClient;
use studio_extension::token::TokenVerifier;

let host = HostClient::new(&host_url, &installation_token)?;
let verifier = TokenVerifier::new(&host_url, "hello", ["shell.navigate"], &host.get_signing_keys().await?);
let context = verifier.verify(bearer_token, now)?;
```

`context` holds `user_id`, `persona`, `permissions`, `installation_id` and `request_id`. A rejection's `code()` is the code from the specification.

Check each webhook. `verify` claims the delivery id at once, so a second copy in flight is refused as `replayed`; if your handler fails, `release` it so the host's retry is accepted:

```rust
use studio_extension::webhook::WebhookReceiver;

let receiver = WebhookReceiver::new(&webhook_secret);
let delivery = receiver.verify(timestamp_header, signature_header, &body, now)?;
match handle(&delivery) {
    Ok(()) => receiver.mark_handled(&delivery),
    Err(_) => receiver.release(&delivery),
}
```

Ids are kept in memory for five minutes, so a restart forgets them: make a handler safe to run twice for the same delivery id, for example by storing the id with its result. `Extension` also refuses a request token it has already accepted (`replayed`) until the token expires.

`HostClient` covers every host endpoint: `get_value`, `put_value`, `delete_value`, `publish_event`, `get_user`, `get_health`, `get_signing_keys`.

## Fake host

`studio-fake-host plugin.json [--port 8790] [--persona student] [-- command]` serves the host API, signs proxied requests for one test person, and delivers signed webhooks when you `POST /fake/events/<event>` or `POST /fake/schedules/<name>`. With a command after `--` it starts your extension with `STUDIO_HOST_URL`, `STUDIO_INSTALLATION_TOKEN` and `STUDIO_WEBHOOK_SECRET` set. In tests, use `FakeHost::start` directly.

## Tests

```bash
cargo test -p studio-extension
```

The tests run the shared conformance vectors in `spec/plugin-protocol/v1/conformance`.

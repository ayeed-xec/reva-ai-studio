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

Check each proxied request:

```rust
use studio_extension::client::HostClient;
use studio_extension::token::TokenVerifier;

let host = HostClient::new(&host_url, &installation_token)?;
let verifier = TokenVerifier::new(&host_url, "hello", ["shell.navigate"], &host.get_signing_keys().await?);
let context = verifier.verify(bearer_token, now)?;
```

`context` holds `user_id`, `persona`, `permissions`, `installation_id` and `request_id`. A rejection's `code()` is the code from the specification.

Check each webhook, then mark it handled once your handler succeeds:

```rust
use studio_extension::webhook::WebhookReceiver;

let receiver = WebhookReceiver::new(&webhook_secret);
let delivery = receiver.verify(timestamp_header, signature_header, &body, now)?;
receiver.mark_handled(&delivery);
```

`HostClient` covers every host endpoint: `get_value`, `put_value`, `delete_value`, `publish_event`, `get_user`, `get_health`, `get_signing_keys`.

## Fake host

`studio-fake-host plugin.json [--port 8790] [--persona student] [-- command]` serves the host API, signs proxied requests for one test person, and delivers signed webhooks when you `POST /fake/events/<event>` or `POST /fake/schedules/<name>`. With a command after `--` it starts your extension with `STUDIO_HOST_URL`, `STUDIO_INSTALLATION_TOKEN` and `STUDIO_WEBHOOK_SECRET` set. In tests, use `FakeHost::start` directly.

## Tests

```bash
cargo test -p studio-extension
```

The tests run the shared conformance vectors in `spec/plugin-protocol/v1/conformance`.

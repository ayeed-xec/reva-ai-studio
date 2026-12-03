# Building a REVA AI Studio extension

An extension (the studio calls it an add-on) is a separate web service that adds pages, form routes, reactions to studio events and scheduled jobs to REVA AI Studio. It runs as its own program, the studio proxies people's requests to it, and an administrator decides what it may do. The contract is [spec/plugin-protocol/v1](../spec/plugin-protocol/v1/README.md); this guide shows how to build one by walking through the three extensions the team runs in production.

| Extension | What it does for people | What it teaches |
|---|---|---|
| [`extensions/labfeedback`](../extensions/labfeedback) | Students rate each published lab; faculty read averages and comments | Reacting to a studio event; the key-value store |
| [`extensions/notices`](../extensions/notices) | Faculty post notices that everyone signed in reads | A page that changes with the reader's permissions; a schedule; publishing an event |
| [`extensions/officehours`](../extensions/officehours) | Faculty publish office hours; students book 15-minute times | Several form routes; looking people up; keeping a rule safe under concurrent use |

All three are written in Rust with the SDK in [`sdk/rust`](../sdk/rust). Python and TypeScript SDKs exist too; [`examples/python-hello`](../examples/python-hello) is the smallest complete extension outside Rust and the place to start if you prefer Python. Each extension's README explains its code file by file.

## 1. The shape of an extension

```text
extensions/notices/
  plugin.json          the manifest: what the extension asks for and offers
  Cargo.toml
  src/main.rs          start-up: one call to studio_extension::extension::run
  src/lib.rs           the router and its handlers
  src/notice.rs        the rules, as pure functions with unit tests
  src/store.rs         how the data sits in the key-value store
  src/pages.rs         server-rendered HTML
  tests/fake_host.rs   end-to-end tests through the SDK's fake host
  README.md
```

Keep that split. The rules file has no I/O and takes `now` as an argument, so its tests are fast and exact; the handlers only read, call a rule, write and render.

## 2. The manifest

`plugin.json` is the contract. The studio validates it against [manifest.schema.json](../spec/plugin-protocol/v1/manifest.schema.json) when an administrator installs the extension, shows the administrator what it asks for, and refuses at run time anything it does not declare. The SDK refuses the same.

```json
{
  "protocol": "v1",
  "id": "notices",
  "name": "Notices",
  "version": "1.0.0",
  "base_url": "http://127.0.0.1:8812",
  "permissions": ["labs.publish", "people.list_users", "shell.navigate"],
  "pages": [
    { "path": "/notices", "label": "Notices", "section": "Teaching", "permission": "shell.navigate" }
  ],
  "routes": [
    { "method": "POST", "path": "/notices", "permission": "labs.publish" },
    { "method": "POST", "path": "/remove", "permission": "labs.publish" }
  ],
  "schedules": [
    { "name": "remove_expired", "cron": "0 1 * * *", "path": "/schedules/remove-expired" }
  ]
}
```

- `id` names the extension everywhere: its pages are at `/api/ext/<id>/...`, it is the audience of every request token, and it prefixes every event it publishes (`notices.posted`).
- `base_url` is where the studio reaches it. The production extensions listen on `127.0.0.1` ports 8811 to 8813, next to the studio, and are never exposed to the network.
- The extensions compile `plugin.json` into the program with `include_str!`, so the binary is the whole deployment.

## 3. Permissions

A permission is used twice:

1. **On a page or route** it is what the signed-in person must hold. The studio checks it before forwarding, and the SDK checks it again from the request token. `shell.navigate` is held by everyone signed in; `labs.open` by students; `labs.publish` by teachers of a class or lab and by administrators.
2. **In the approved set** it is what the extension itself may do on the studio's API. `people.list_users` is the only one the three extensions use this way: it lets them look up a person's display name.

Ask for the fewest permissions that do the job. The administrator approves all or none, and a new version that asks for more needs a new approval.

A page can serve different people differently. Notices declares its page with `shell.navigate` so everyone can read it, and shows the post form only when the request token also holds `labs.publish`:

```rust
let viewer = Viewer {
    id: &caller.user_id,
    can_post: caller.holds(POST_PERMISSION),
    is_admin: caller.persona == Persona::Admin,
};
```

The form's route is declared with `labs.publish`, so a student who crafts the request by hand is refused by the studio and by the SDK.

## 4. Starting up

```rust
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    studio_extension::extension::run(notices::manifest()?, notices::router).await?;
    Ok(())
}
```

`run` reads `STUDIO_HOST_URL`, `STUDIO_INSTALLATION_TOKEN` and `STUDIO_WEBHOOK_SECRET`, adds `/healthz` (the studio polls it every 30 seconds) and `/plugin.json`, and listens on the port in `base_url`. Until the credentials exist it serves only `/plugin.json`, which is what lets an administrator install it by address before approving it. Settings of your own, such as Office hours' `OFFICEHOURS_UTC_OFFSET`, are read in `main` and passed to the router.

## 5. Pages and routes

The studio shows a page inside its own layout, in a sandboxed frame, and forwards the request with a short-lived **request token** in place of the person's session. Every handler takes the SDK's `Caller` extractor, which verifies that token (signature, issuer, audience, lifetime, approved permissions) and the permission the manifest declares for the method and path. A handler that has a `Caller` is talking to a real, signed-in person who may use it; you never parse a token yourself.

```rust
async fn board(State(app): State<App>, Caller(caller): Caller) -> Result<Html<String>, Unavailable> {
    app.board(&caller, None).await
}
```

The page runs without access to the studio's session, so it is server-rendered HTML with ordinary forms. The frame has no origin of its own, so the browser would send its form posts as another website's: the studio refuses those, and the session cookie would not go with them. `document` therefore adds a small script, the **frame bridge** (protocol section 3.1.1): when the page is inside the shell, a form submit or a click on one of the add-on's own links becomes a message to the shell, the shell checks it came from this add-on's frame and asks only for this add-on's paths, sends it with the person's session (so sign-in, the route's permission and the audit record apply as usual), and hands the answer page back to the frame. Links that lead outside your add-on, such as a meeting link a teacher typed in, open in a new tab, never inside the frame, and a form whose action is outside your add-on is stopped and the shell tells the person nothing was sent. You write plain forms and links; there is nothing to call. If you render a page without `document`, put `page::BRIDGE` in a `<script>` yourself; other languages copy `sdk/rust/src/bridge.js`.

Four habits make a page work inside the shell:

- **Answer a form with a page, not a redirect.** The studio passes back the body and its content type only, and the bridge shows that body in the frame. Each form handler saves, then renders its page again with a message (`message(Tone::Done, ...)` or `Tone::Problem`). If the studio refuses the request (no permission, add-on turned off), the shell shows its message above the frame and the page stays as it was.
- **Use one-segment paths and relative actions.** A page at `/api/ext/officehours/myhours` posts to `action="publish"`, which resolves to `/api/ext/officehours/publish`; links and forms keep working whichever page the browser is on.
- **Look like the studio.** `studio_extension::page::document` wraps the body with the studio's colours, type, spacing and focus styles, inline, with nothing loaded from elsewhere. Escape every value with `escape`.
- **Follow the studio's plain-language rules.** The page title and the main button say what the person is here to do ("Book this time", "Post notice"); every empty state says what to do next; every error says what happened and what to do in one sentence; common choices are already filled in (one week for a notice, the next full hour for office hours). Fields have labels and hints, radio groups have a legend, tables have headers, and repeated buttons carry an `aria-label` naming what they act on.

## 6. Webhooks and schedules

A subscribed event arrives as a signed `POST` to the path in `events`; a schedule arrives the same way at the path in `schedules`, typed `schedule.<name>`. The studio publishes `labs.published` (with `lab_id`, `title`, `assignment_id` and the class's `batch_id`) and `grading.released` (with `assignment_id` and `batch_id`); protocol section 4.1 lists the fields. Hand the raw request to the SDK:

```rust
async fn lab_published(State(app): State<App>, uri: Uri, headers: HeaderMap, body: Bytes) -> Response {
    app.extension
        .receive(uri.path(), &headers, &body, |delivery| app.remember(delivery))
        .await
}
```

`receive` checks the HMAC signature and the timestamp, answers a delivery it has already handled without running your code again, runs your handler, and marks the delivery handled only if the handler succeeded. If the handler fails, the studio gets a `503` and retries with backoff for three days, so a handler must be safe to run twice: Lab feedback's `record_lab` moves a republished lab to the top instead of adding it again.

Schedules are evaluated in the studio's time zone. Notices clears expired notices at 01:00 each day, and also hides expired notices when it renders, so the page is right between runs.

Publishing an event is one call; the type must start with your id:

```rust
host.publish_event("notices.posted", posted_event(&composed)).await
```

## 7. The key-value store

Each installation has a private key-value store on the studio: keys of up to 200 characters, values of any JSON up to 64 KiB. Uninstalling deletes it. There is no listing and no transaction, so design the keys around how pages read them:

| Extension | Keys |
|---|---|
| Lab feedback | `labs` (the 30 most recent labs) and `feedback.<lab id>` (one lab's ratings) |
| Notices | `notices` (the newest 50) |
| Office hours | `sessions` (upcoming office hours, with their bookings) |

Each extension keeps every read-change-write behind one lock (`App::writes`), so two requests cannot overwrite each other; this is what makes "a time is booked once" hold when two students press the button together. It relies on one running copy of each extension, which is how the units deploy them.

## 8. Tests

Three levels, all run in CI:

1. **Rules**: unit tests next to the pure functions (`cargo test -p officehours` runs `hours::tests`).
2. **Through the fake host**: `tests/fake_host.rs` starts `studio_extension::fake_host::FakeHost` and the extension on free ports, sends requests through the fake host's proxy, delivers signed events and schedules, and asserts on the HTML people would see. It also checks that a request without a valid token and a webhook signed with another secret are refused.
3. **Against the real studio**: [`extensions/real-host.sh`](../extensions/real-host.sh) starts `studio-server` on PostgreSQL with a teacher and two students, starts each extension without credentials, installs it by its `plugin.json` address, approves it, restarts it with the credentials, and walks through each journey as each person, including the refusals. The CI job "First-party extensions against the real host" runs it.

## 9. Deploying

`deploy/rivo/build-release.sh` builds the three binaries into the release's `bin/` and ships their systemd user units in `deploy/extensions/`. Each unit runs `~/reva-studio/current/bin/<id>` and reads its credentials from `~/reva-studio/secrets/extensions/<id>.env`, which only the deploy user can read and which never enters the repository. [RUNBOOK.md section 7](RUNBOOK.md#7-first-party-extensions) has the steps: start the unit, install by address from **Manage add-ons**, approve, put the token and secret in the environment file, restart.

## 10. Your own extension

1. Copy the extension closest to what you need into `extensions/<your id>/` and add it to `members` in the root `Cargo.toml`.
2. Change `id`, `name` and a free port in `plugin.json`; declare every page, route, event and schedule; ask for the fewest permissions.
3. Write the rules first, with tests; then the store, the pages and the handlers.
4. Add a journey for it to `extensions/real-host.sh`, a unit in `deploy/rivo/extensions/`, and its binary to `build-release.sh`.

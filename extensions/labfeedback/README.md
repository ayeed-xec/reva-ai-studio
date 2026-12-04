# Lab feedback

After a lab is published, students rate it from 1 to 5 and may leave a short comment. Faculty see, for each lab, the average rating and the comments, newest first, with names hidden unless they choose to show them.

| Who | Page | Needs |
|---|---|---|
| Students | **Lab feedback** (`/feedback`) | `labs.open` |
| Faculty | **Lab feedback results** (`/results`) | `labs.publish` |

It is one of the three first-party extensions; [docs/EXTENSIONS_GUIDE.md](../../docs/EXTENSIONS_GUIDE.md) walks through all of them. This one shows how an extension **reacts to a host event** and keeps its data in the **installation key-value store**.

## Run it

```bash
cargo test -p labfeedback
cargo run -p studio-extension --bin studio-fake-host -- extensions/labfeedback/plugin.json -- cargo run -p labfeedback
```

With the fake host running, in a second terminal:

```bash
curl -X POST -d '{"lab_id": "lab-1", "title": "Tokenisers"}' http://127.0.0.1:8790/fake/events/labs.published
```

Then open `http://127.0.0.1:8790/api/ext/labfeedback/feedback` and `http://127.0.0.1:8790/api/ext/labfeedback/results` in a browser.

## Known limits

Feedback is kept per lab, not per class. The `labs.published` event names the class (`batch_id`), but a request from a person carries only their user id, persona and permissions (protocol v1, section 3.2), and the host API has no call that returns a person's classes. So:

- every student with `labs.open` sees the 30 most recently published labs, including labs published only to other classes, and can rate any of them;
- every faculty member with `labs.publish` sees the results of every lab, whichever class gave them.

Filtering by class needs the person's batch ids in the request token or a host API call for them. Either is a change to the extension protocol and to all three SDKs, so it waits for protocol v2.

## The code, file by file

### `plugin.json`

The contract with the host. It asks for three permissions: `labs.open` and `labs.publish` guard the two pages, and `people.list_users` lets the extension turn a user id into a name on the results page. It declares one `POST /feedback` route for the rating form and subscribes to `labs.published` at `/events/labs-published`. The host refuses anything that is not declared here, and so does the SDK.

`base_url` is `http://127.0.0.1:8811`, the port the production unit uses. The file is compiled into the program (`include_str!` in `src/lib.rs`), so the binary is all you deploy.

### `src/main.rs`

Seven lines: `studio_extension::extension::run(manifest, router)`. `run` reads `STUDIO_HOST_URL`, `STUDIO_INSTALLATION_TOKEN` and `STUDIO_WEBHOOK_SECRET`, adds `/healthz` and `/plugin.json`, and listens on the port in `base_url`. Before the credentials exist it serves only `/plugin.json`, so an administrator can install it by address.

### `src/lib.rs`

The routes and their handlers.

- `router` maps each path in `plugin.json` to a handler. The state, `App`, holds the `Extension` (the SDK's view of the host) and a lock that makes each read-change-write of the store happen one at a time.
- Every page and form handler takes `Caller(caller)`. That SDK extractor checks the request token the host signed, then checks the person holds the permission `plugin.json` declares for that method and path. A handler never sees an unchecked request.
- `give_feedback` reads the form, calls the pure `feedback::check`, saves, and renders the same page again with a message. Pages answer form posts with a page rather than a redirect, because the host passes back the body and its type, not a `Location` header.
- `lab_published` hands the raw body and headers to `extension.receive`, which verifies the webhook signature and timestamp, ignores a delivery it has already handled, runs `remember`, and only then marks the delivery handled. If `remember` fails, the host gets a `503` and sends the event again later.
- `Unavailable` turns a failed host call into a page that says what happened and what to do, in place of a raw error.

### `src/feedback.rs`

The rules, with no I/O and no clock: a `Rating` can only hold 1 to 5, comments are trimmed and at most 280 characters, a student's second rating replaces the first, the average is rounded to one decimal with integer arithmetic, comments are listed newest first, and the lab list keeps the 30 most recent labs. Every rule has a unit test in the same file.

### `src/store.rs`

How the data sits in the key-value store: the key `labs` holds the list of published labs, and `feedback.<lab id>` holds that lab's ratings. Each key is one JSON value of at most 64 KiB, which is why comments are short and the list is capped.

### `src/pages.rs`

Server-rendered HTML. The page runs in a sandboxed frame without access to the studio's session, so everything is plain HTML with forms and no script of its own. `studio_extension::page::document` supplies the studio's colours, type and focus styles, so the page looks at home in the shell without loading anything from outside, and the SDK's frame bridge, which lets the shell carry the rating form for the page (see the guide, section 5). Every value from a person goes through `escape`. Radio buttons sit in a `fieldset` with a `legend`, each field has a `label`, and messages carry `role="status"` or `role="alert"`.

### `tests/fake_host.rs`

Starts the SDK's `FakeHost` and the extension on free ports and drives them through the host's proxy: a published lab appears, a rating is saved and averaged, names stay hidden until asked for, incomplete forms explain what to fix, and requests or webhooks that did not come from the host are refused. `extensions/real-host.sh` runs the same journey against the real `studio-server` in CI.

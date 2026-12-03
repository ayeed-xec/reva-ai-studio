# Extension protocol v1

An extension is a separate HTTP service that adds pages, routes, event reactions and scheduled work to REVA AI Studio. This document is the contract between the host (`studio-server`) and an extension. It is normative: "must" and "must not" are requirements, and the conformance suite in [`conformance/`](conformance/) states the same rules as test vectors.

| File | What it defines |
|---|---|
| [`manifest.schema.json`](manifest.schema.json) | The extension's manifest, `plugin.json` (JSON Schema 2020-12) |
| [`openapi.json`](openapi.json) | The host endpoints an extension calls (OpenAPI 3.1) |
| [`conformance/request-tokens.json`](conformance/request-tokens.json) | Request-token verification vectors |
| [`conformance/webhooks.json`](conformance/webhooks.json) | Webhook signature verification vectors |
| [`conformance/manifests.json`](conformance/manifests.json) | Manifests the schema must accept or reject |

All times are Unix seconds (UTC) unless a field says otherwise. All JSON is UTF-8.

## 1. Lifecycle

1. The developer runs the extension and publishes `plugin.json` at `<base_url>/plugin.json`.
2. An admin installs it from the admin console by giving that URL. The host fetches the manifest, validates it against `manifest.schema.json` and the rules in section 2.2, and shows the admin the requested permissions and event subscriptions.
3. Nothing is active until the admin approves. Approval creates an **installation** with:
   - an installation id (UUID);
   - an **installation token**, the bearer credential the extension uses on the host API (section 6);
   - a **webhook secret**, the HMAC key for webhooks and scheduled callbacks (section 4).
   The host shows the token and the secret once. The admin hands them to whoever runs the extension.
4. The extension reads its settings from the environment:

   | Variable | Value |
   |---|---|
   | `STUDIO_HOST_URL` | The host origin, such as `https://studio.example.edu`. It is also the token issuer. |
   | `STUDIO_INSTALLATION_TOKEN` | The installation token |
   | `STUDIO_WEBHOOK_SECRET` | The webhook secret |

5. A new manifest version is a new approval if it requests a permission or an event the installation does not already have. Until then the host keeps serving the previously approved manifest.
6. Uninstalling revokes the installation token, the webhook secret and every key-value entry of the installation.

The approved permission set of an installation is always a subset of the manifest's `permissions`.

## 2. Manifest

### 2.1 Shape

```json
{
  "protocol": "v1",
  "id": "hello",
  "name": "Hello",
  "version": "1.0.0",
  "base_url": "http://127.0.0.1:8801",
  "permissions": ["shell.navigate", "people.list_users"],
  "pages": [
    { "path": "/hello", "label": "Hello", "section": "Extensions", "permission": "shell.navigate" }
  ],
  "routes": [
    { "method": "GET", "path": "/greeting", "permission": "shell.navigate" }
  ],
  "events": [
    { "event": "labs.published", "path": "/events/labs-published" }
  ],
  "schedules": [
    { "name": "daily_digest", "cron": "0 7 * * *", "path": "/schedules/daily-digest" }
  ]
}
```

| Field | Meaning |
|---|---|
| `protocol` | Always `"v1"` for this version. |
| `id` | Lowercase letters and digits, 2 to 32 characters, starting with a letter. It names the extension in `/api/ext/<id>/`, it is the token audience, and it prefixes the events the extension publishes. |
| `name` | What people see in the admin console. |
| `version` | Semantic version of the extension. |
| `base_url` | Where the host reaches the extension: `http` or `https`, no credentials, query or fragment, no trailing slash. |
| `permissions` | The host permissions the extension requests, from the fixed list in section 2.3. The admin approves them all or none. |
| `pages` | Navigation entries. Each `path` is a `GET` path the extension serves as an HTML document. |
| `routes` | The paths the host proxies (section 3). |
| `events` | Host events delivered as webhooks to `path` (section 4). |
| `schedules` | Callbacks on a cron expression, delivered to `path` (section 5). |

Paths start with `/`, use the characters `A-Z a-z 0-9 . _ ~ - /`, and may contain `{name}` segments that match exactly one path segment. `/healthz` and `/plugin.json` are reserved.

### 2.2 Rules the host checks beyond the schema

- Every `permission` on a page or route appears in the manifest's `permissions`.
- No two routes share a method and a path; no page path equals a `GET` route path.
- The `id` does not equal a core plugin id, nor `ext`, `shell` or `extensions`.
- Every subscribed event is one the host publishes, or `<other extension id>.<name>` of an installed extension.
- `schedules[].name` values are unique.
- `base_url` uses `https` unless its host is `localhost` or a `127.0.0.0/8` address. A host written as a private, link-local, shared (`100.64.0.0/10`) or unspecified IPv4 address is refused. A name is not resolved, so a name that points at a private address is the administrator's call on the review screen.

### 2.3 Permissions an extension may request

The list is the host's own permission names, minus the internal `sample.*` set. The schema enumerates it; the host adds to it only in a new protocol version.

`admin.configure`, `admin.view_audit`, `booking.book_researcher_slice`, `booking.manage`, `booking.queue_job`, `chat.use`, `finetune.run`, `finetune.run_research`, `gateway.configure`, `gateway.use`, `grading.release`, `grading.review`, `grading.submit`, `labs.author`, `labs.open`, `labs.publish`, `monitoring.acknowledge`, `monitoring.view`, `notifications.configure`, `notifications.set_preferences`, `people.approve_request`, `people.endorse_request`, `people.list_users`, `people.manage_cohorts`, `people.request_compute`, `people.view_own_cohorts`, `releases.view`, `shell.navigate`.

A permission has two uses. On a page or route it is what the signed-in person must hold. In the approved set it is what the installation token may do on the host API. `shell.navigate` is held by every persona, so a page or route guarded by it is open to everyone signed in.

## 3. Proxied requests and the request token

### 3.1 Proxy

A request to `/api/ext/<id>/<rest>` on the host is handled in this order:

1. Sign-in. The host answers `401` without a session.
2. Route match: method and path against the manifest's `routes` and, for `GET`, `pages`. No match is `404`.
3. Permission: the person must hold the route's `permission`. Otherwise `403`.
4. Audit record: who, which installation, method, path, and later the status.
5. Health: if the extension is unavailable (section 7) the host answers `503` with code `extension_unavailable` and does not forward.
6. Forward to `<base_url>/<rest>` with the same method, query string, `Content-Type` and body. The host removes `Cookie`, `Authorization` and every `Studio-*` header from the incoming request, and adds `Authorization: Bearer <request token>`. It waits at most 30 seconds.

The host builds the upstream URL only from `base_url` and the validated path; it never forwards to a host taken from the request.

A page is shown inside the shell at `/addons/<id><path>`, in an `<iframe sandbox="allow-scripts allow-forms allow-popups allow-popups-to-escape-sandbox">` whose source is `/api/ext/<id><path>`; the host also answers every proxied request with `Content-Security-Policy: sandbox allow-scripts allow-forms allow-popups allow-popups-to-escape-sandbox`, so the page is sandboxed even when opened on its own. The frame never gets `allow-same-origin` or `allow-top-navigation`. Without `allow-same-origin`, script in the page cannot use the person's session, so in v1 a page is a server-rendered view; it reaches data through the extension's own back end, not through the browser.

#### 3.1.1 Frame bridge (additive in v1)

The frame has an opaque origin. A form it submits itself reaches the host as a cross-site request: the host refuses every cross-site write (`403`, code `cross_site_request`), and the browser does not send the `SameSite=Lax` session cookie on it. So the shell carries the page's requests for it:

1. The page posts a message to its parent: `{"kind": "studio-ext-request", "method": "GET" | "POST", "path": "/api/ext/<id>/<rest>[?query]", "body": "<form-urlencoded fields>", "contentType": "application/x-www-form-urlencoded"}`. `body` is empty for `GET`.
2. The shell accepts the message only when all of these hold, and otherwise sends nothing and tells the person: the message's `source` is the window of the frame the shell opened for this extension; `method` is `GET` or `POST` (what an HTML form can send); `path` starts with `/api/ext/<id>/` for this frame's extension, and no path segment is `.` or `..` or contains `/` or `\`, also after percent-decoding; `contentType` is form-urlencoded; a `GET` carries no body.
3. The shell sends the request itself, from the studio's origin with the person's session, so section 3.1 applies unchanged: sign-in, the route match against the manifest, the route's permission, the audit record and the forwarding all happen exactly as for any other request.
4. If the answer is HTML (any status), the shell posts `{"kind": "studio-ext-response", "html": "<the answer body>"}` to the frame, and the page replaces its document with it (`document.open`, `write`, `close`), keeping its own address, sandbox and the host's page policy. Any other answer is the host's error shape (section 6); the shell shows its `message` above the frame and leaves the page as it was.

Script in the page still never sees the session, the cookie or any studio data: it can only ask the shell to call its own extension's routes, which it could already reach through the host. A page on another website cannot use the bridge, because the shell checks the sender is its own frame, and it cannot post to `/api/ext/` directly, because cross-site writes are refused.

The page is responsible for step 1 and for applying step 4. The Rust SDK's `studio_extension::page::document` includes the script (`page::BRIDGE`, about 40 lines, also usable on its own); an extension in another language copies [`sdk/rust/src/bridge.js`](../../../sdk/rust/src/bridge.js) into a `<script>` in each page. The add-on's own part of the address is `/api/ext/<id>/` on the studio's origin. The script:

- turns every `GET` or `POST` form submit whose action is inside the add-on, and every click on a link inside the add-on, into a request message;
- stops a form whose action is outside the add-on and sends the shell a request message with the full address, which the shell refuses and explains to the person, so nothing leaves the page;
- gives every link outside the add-on (another website, another studio page, another add-on) `target="_blank"` and `rel="noopener noreferrer"`, so it opens in a new tab. `allow-popups-to-escape-sandbox` lets that tab be an ordinary page.

So nothing but the add-on's own pages is ever shown inside the frame, and only the add-on's own pages can send the shell request messages. A page without the script still works for reading; its forms only work outside the shell, and its links to other sites open inside the frame. Because the frame keeps its address, forms and links should use relative actions, and a form should be answered with the resulting page rather than a redirect: the host passes back the body and its content type, not `Location`.

### 3.2 Token format

The request token is a JWT (RFC 7519) in compact form, signed with **Ed25519** (`alg` `EdDSA`, RFC 8037) by a host key.

Header:

```json
{ "alg": "EdDSA", "typ": "JWT", "kid": "2026-12" }
```

Claims, all required:

| Claim | Type | Meaning |
|---|---|---|
| `iss` | string | The host origin, equal to `STUDIO_HOST_URL` |
| `aud` | string | The extension id |
| `sub` | string (UUID) | The person's user id |
| `installation_id` | string (UUID) | The installation the request is for |
| `persona` | string | One of `student`, `faculty`, `researcher`, `admin` |
| `permissions` | array of strings | The person's permissions intersected with the installation's approved set |
| `jti` | string | Request id, unique per proxied request, also written in the audit record |
| `iat` | integer | Issued at |
| `exp` | integer | Expiry; `exp - iat` is between 1 and 60 |

The host publishes its public keys as a JWK set (RFC 7517) at `GET /.well-known/jwks.json`. Each key is `{"kty": "OKP", "crv": "Ed25519", "x": <base64url public key>, "kid": ..., "alg": "EdDSA", "use": "sig"}`. During a key rotation the set holds the old and the new key for at least 10 minutes.

### 3.3 Why Ed25519 and not HMAC

- **The extension cannot mint tokens.** With a per-installation HMAC secret, anyone holding the extension's secret could forge a request as any user with any permission, and the secret would sit in every extension's environment. With Ed25519 only the host holds the private key; an extension, and anyone who steals its configuration, can verify tokens but not create them.
- **No secret to hand out for verification.** The verification key is public and served at a well-known URL, so installing an extension adds no secret for this purpose, and key rotation is a host-side change that extensions pick up by refetching the key set.
- **It matches the architecture.** `docs/ARCHITECTURE.md` section 4.7 already commits to an Ed25519 JWT with a JWK set. Every target language verifies Ed25519 with a library already in common use: `cryptography` in Python, `node:crypto` in Node, `ring` in Rust.
- **Cost is negligible.** One Ed25519 signature per proxied call is tens of microseconds, well inside the proxy's budget.

Webhooks keep HMAC (section 4): there the extension is the verifier of a message only the host sends, the secret is already per installation, and HMAC is the scheme every webhook library expects.

### 3.4 Verification

A verifier is configured with the issuer (`STUDIO_HOST_URL`), the audience (the manifest `id`), the approved permission set (the manifest's `permissions`) and the host's key set. It takes `now` from its clock and allows a leeway of **5 seconds**. It checks in this order and stops at the first failure, reporting the code shown:

| Step | Check | Code |
|---|---|---|
| 1 | Three non-empty base64url segments without padding; the header is a JSON object | `malformed` |
| 2 | Header `alg` is exactly `EdDSA` | `unsupported_algorithm` |
| 3 | Header `kid` names a key in the key set | `unknown_key` |
| 4 | The Ed25519 signature over `<header segment>.<payload segment>` (ASCII) verifies | `bad_signature` |
| 5 | The payload is a JSON object with every claim of section 3.2 of the right type, `persona` is one of the four values, and `exp > iat` | `malformed` |
| 6 | `iss` equals the configured issuer | `wrong_issuer` |
| 7 | `aud` equals the configured audience | `wrong_audience` |
| 8 | `now < exp + 5` | `expired` |
| 9 | `iat <= now + 5` | `not_yet_valid` |
| 10 | `exp - iat <= 60` | `lifetime_too_long` |
| 11 | Every entry of `permissions` is in the approved set | `permission_not_approved` |

An extension that does not find the token's `kid` may refetch the key set once, at most once a minute, before reporting `unknown_key`. A request whose token fails is answered `401` with code `invalid_request_token`. An extension must also refuse a route whose declared permission is missing from the token's `permissions` (`403`), even though the host has already checked it.

## 4. Webhooks

### 4.1 Delivery

For each subscribed event the host sends `POST <base_url><path>` with `Content-Type: application/json` and this body:

```json
{
  "id": "0193f7a2-5c1e-7b55-9d4e-0c8f6a1e2b3c",
  "type": "labs.published",
  "occurred_at": "2027-01-01T00:00:00Z",
  "installation_id": "0193f7a2-0000-7000-8000-000000000001",
  "data": { "lab_id": "0193f7a2-1111-7000-8000-000000000002", "title": "Tokenisers", "assignment_id": "0193f7a2-2222-7000-8000-000000000003", "batch_id": "0193f7a2-3333-7000-8000-000000000004" }
}
```

`id` is the event id, the same on every retry. `data` is the event's JSON form as the host documents it for each event type:

| Event | When | `data` |
|---|---|---|
| `labs.published` | A lab version was published to a class (one event per class) | `lab_id`, `title`, `assignment_id` (this publication), `batch_id` (the class it was published to) |
| `grading.released` | The grades of one publication were released to its class | `assignment_id`, `batch_id` |

New fields may be added to `data`; a receiver ignores fields it does not know. Deliveries come from the host's outbox, at least once: any answer other than `2xx` within 10 seconds is retried with exponential backoff (30 s, doubling, up to 6 hours between attempts) for 3 days. Each attempt is signed afresh with the current timestamp.

### 4.2 Signature

| Header | Value |
|---|---|
| `Studio-Webhook-Timestamp` | Unix seconds when this attempt was signed, as decimal digits |
| `Studio-Webhook-Signature` | One or more `v1=<hex>` entries separated by `,` |

`<hex>` is the lowercase hex HMAC-SHA256 of the signed payload, keyed with the UTF-8 bytes of the webhook secret. The **signed payload** is the timestamp header value, a full stop, and the raw request body bytes exactly as received:

```text
signed_payload = timestamp + "." + body
```

While a secret is being rotated the host sends one `v1=` entry per active secret. Entries with another scheme prefix are ignored.

### 4.3 Verification

A receiver checks in this order and stops at the first failure:

| Step | Check | Code |
|---|---|---|
| 1 | Both headers are present | `missing_header` |
| 2 | The timestamp is decimal digits; the signature header has at least one `v1=` entry of 64 hex digits | `malformed_header` |
| 3 | `abs(now - timestamp) <= 300` (5 minutes) | `timestamp_outside_tolerance` |
| 4 | One `v1=` entry equals the expected HMAC, compared in constant time | `bad_signature` |
| 5 | The body is a JSON object with string `id`, `type`, `occurred_at`, `installation_id` and an object `data` | `malformed_body` |
| 6 | The event `id` is not one the receiver already handled within the tolerance window | `replayed` |

The receiver records an `id` only after its handler succeeds, and keeps it for at least 300 seconds after the delivery's timestamp. A `replayed` delivery is answered `200` without running the handler again, so the host stops retrying; every other failure is answered `401` with code `invalid_webhook_signature` (`400` with `malformed_body` for step 5). Extensions that need exactly-once effects keep handled ids in their own store for longer.

## 5. Scheduled callbacks

For each entry in `schedules` the host evaluates the 5-field cron expression (minute, hour, day of month, month, day of week) in the host's configured time zone, and at each due time delivers a webhook to the entry's `path`, exactly as in section 4, with `type` set to `schedule.<name>` and `data` set to `{"scheduled_for": "<RFC 3339 time>"}`. A missed run while the extension is unavailable is delivered once when it returns, not once per missed slot.

## 6. Host API

The extension calls the host with `Authorization: Bearer <installation token>`. The installation token is opaque; extensions must not parse it. Each call is checked against the installation's approved permissions, rate-limited per installation, and written to the audit log. [`openapi.json`](openapi.json) is the full description:

| Operation | Endpoint | Permission |
|---|---|---|
| Read a stored value | `GET /api/extensions/v1/kv/{key}` | none |
| Store a value | `PUT /api/extensions/v1/kv/{key}` | none |
| Delete a value | `DELETE /api/extensions/v1/kv/{key}` | none |
| Publish an event | `POST /api/extensions/v1/events` | none; `type` must start with `<id>.` |
| Look up a person | `GET /api/extensions/v1/users/{user_id}` | `people.list_users` |
| Check the host and the token | `GET /api/extensions/v1/health` | none |
| Host signing keys | `GET /.well-known/jwks.json` | public |

Key-value entries belong to the installation and nobody else can read them. Keys are 1 to 200 characters of `A-Z a-z 0-9 . _ : -`; a value is any JSON value up to 64 KiB once serialised.

Errors use the host's one error shape, `{"code": "...", "message": "..."}`, where `code` is stable and `message` is a sentence for a person. `429` carries `Retry-After` in seconds.

## 7. Health

Every extension serves `GET /healthz` without a token and answers `200` while it can serve requests. The host polls it every 30 seconds with a 5-second timeout. After three failed polls in a row the extension is **unavailable**: its routes and pages answer `503` with code `extension_unavailable` and the message "This extension is not responding. Try again in a few minutes, or tell your administrator.", webhooks wait in the outbox, and the admin console shows the status. One successful poll makes it available again. Core routes are never affected.

## 8. Versioning

The protocol version is the path segment `v1` here, the manifest's `protocol` field and the `/api/extensions/v1` prefix. Additive changes (new optional manifest fields, new host endpoints, new permissions in the list, new event types) stay in `v1`; anything that would make a conforming v1 extension or verifier fail is `v2`. The host supports the current and the previous major version.

## 9. Conformance

The vectors in `conformance/` are language-neutral JSON. An SDK, or an extension written without one, conforms when it gives the expected result for every vector:

- `request-tokens.json`: for each case, verify `token` with the suite's `verifier` settings, its `jwks` and the case's `now`. The result is `valid` with the listed context, or the listed rejection code from section 3.4.
- `webhooks.json`: for each case, feed the `deliveries` in order to one fresh receiver configured with `secret`, at the case's `now`, treating each accepted delivery as handled. Each delivery's result is `valid` or the code from section 4.3. A case may list `signature`, the exact header a signer must produce for that timestamp and body.
- `manifests.json`: each manifest is accepted or rejected by `manifest.schema.json` as `valid` says.

The signing key in the vectors is the RFC 8032 section 7.1 test key 1; it is public and must never be used by a host.

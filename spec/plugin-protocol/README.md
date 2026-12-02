# REVA AI Studio plugin protocol, version 1

An extension is a separate HTTP service, written in any language, that adds routes, pages and event handlers to REVA AI Studio. The host never loads its code. This folder is the whole contract between the two; [ARCHITECTURE.md section 4.7](../../docs/ARCHITECTURE.md) explains why it is shaped this way.

| File | Defines |
|---|---|
| [manifest.schema.json](manifest.schema.json) | `plugin.json`, the manifest an extension serves |
| [request-token.md](request-token.md) | The signed token on every request the host forwards to an extension |
| [deliveries.md](deliveries.md) | Signed webhooks: subscribed events and scheduled callbacks |
| [host-api.openapi.json](host-api.openapi.json) | The host endpoints an extension calls: key-value store, schedules, event publishing, health |
| [ui.md](ui.md) | The web component an extension ships for its pages |
| [events.md](events.md) | The events an extension can subscribe to |
| [vectors/](vectors) | Test vectors every SDK checks itself against |
| [conformance/](conformance) | The suite that checks a running extension, in any language, against this protocol |

The SDKs in [`sdk/python`](../../sdk/python), [`sdk/typescript`](../../sdk/typescript) and [`sdk/rust`](../../sdk/rust) implement this protocol. An extension in another language implements it directly and proves it with the conformance suite.

## Lifecycle

1. The developer runs the extension where the host can reach it and publishes its manifest at `<base_url>/plugin.json`.
2. An admin installs it from the admin console by entering the manifest URL. The host validates the manifest against the schema and shows the permissions it defines and the host permissions it requests.
3. Nothing is active until the admin approves. Approval creates an **installation**, which holds an installation token and a webhook secret. The admin gives both to the extension's environment.
4. The host polls `<base_url>/healthz`, proxies the declared routes, shows the pages in the navigation, and delivers subscribed events.

## What an extension serves

All paths are relative to `base_url`.

| Path | Caller proves itself with | Answer |
|---|---|---|
| `GET /plugin.json` | nothing | The manifest, `application/json` |
| `GET /healthz` | nothing | `200` with `{"status":"ok"}` while ready, `503` otherwise |
| each entry in `routes` | a [request token](request-token.md) holding the route's permission | Whatever the route does |
| `GET` on `ui.module` | a [request token](request-token.md) | The page module, `text/javascript` |
| `POST` on `webhook.path` | a [delivery signature](deliveries.md) | `2xx` once the event is accepted |
| `POST` on each `callbacks[].path` | a [delivery signature](deliveries.md) | `2xx` once the callback is accepted |

The host forwards a request for `/api/ext/<id>/<path>` only when `<path>` matches a declared route or the UI module, and only after it has signed the caller in, checked the route's permission and written the audit record. It never forwards the caller's cookies. An extension still checks the token and the permission itself: the host is not the only line of defence.

An authentication failure is `401` and a missing permission is `403`, each with the host's error body:

```json
{ "code": "invalid_request_token", "message": "The request token has expired. Retry the request." }
```

## Manifest rules beyond the schema

The schema checks each field; the host and the conformance suite also check how fields relate:

1. Every name in `permissions` starts with the extension's `id` and a dot, and no name appears twice.
2. Every route's and every page's `permission` is one the extension defines.
3. No two routes share a method and a path, and no two pages share a `path` or an `element`.
4. The module path, the webhook path and each callback path differ from each other and from every route path, and no path is `/plugin.json` or `/healthz`.
5. No two callbacks share a name.
6. `base_url` is the URL the manifest was fetched from, less `/plugin.json`.

## Permissions

Every permission name is `<owner>.<action>` in lower case, such as `labs.open`. An extension defines its own permissions under its id (`lab-feedback.view`) and suggests which personas hold them; the admin decides at approval. It also requests **host permissions**, which limit what its installation token can do:

| Host permission | Allows |
|---|---|
| `kv.read` | Reading the installation's key-value store |
| `kv.write` | Writing and deleting in the key-value store |
| `schedules.manage` | Creating, listing and deleting scheduled callbacks |
| `events.publish` | Publishing events under the extension's id |

A permission from the public API, such as `labs.open`, lets the installation token call that part of the API.

## Configuration an SDK reads

| Variable | Meaning |
|---|---|
| `STUDIO_HOST_URL` | The host's origin. It is the token issuer and the base of the host API and of `/.well-known/jwks.json`. |
| `STUDIO_EXTENSION_URL` | The extension's own `base_url`, as written into its manifest. |
| `STUDIO_INSTALLATION_TOKEN` | The installation token for the host API. |
| `STUDIO_WEBHOOK_SECRET` | The webhook secret. During a rotation, the new and the old secret separated by a space. |
| `PORT` | The port the extension listens on. |

## Versioning

The protocol version is the manifest's `protocol` field and the `v1` in `/api/extensions/v1`. A change that an existing extension could notice, such as a new required field or a new check, is a new major version. The host supports the current and the previous major version at the same time, so an extension can move at its own pace. Adding an optional manifest field, a host endpoint or an event type is not a new version, and every implementation ignores fields it does not know.

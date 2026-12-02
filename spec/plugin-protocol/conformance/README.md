# Protocol conformance suite

Checks a running extension, written in any language, against plugin protocol v1. It plays the host: it serves a key set and the host API in memory, signs request tokens and deliveries, and calls the extension the way the host would, including with forged tokens and deliveries the extension must refuse.

Needs Node 22.18 or later. It talks to the extension only over HTTP, so the extension's language does not matter.

```bash
npm ci --prefix spec/plugin-protocol/conformance
```

## Let the suite start the extension

The suite picks free ports, generates an installation token and a webhook secret, starts the command with `STUDIO_HOST_URL`, `STUDIO_EXTENSION_URL`, `STUDIO_INSTALLATION_TOKEN`, `STUDIO_WEBHOOK_SECRET` and `PORT` set, waits for `/healthz`, runs every check and stops the extension.

```bash
npm --prefix spec/plugin-protocol/conformance run check -- --launch "python -m lab_feedback"
```

## Check an extension that is already running

Start the extension with `STUDIO_HOST_URL=http://127.0.0.1:7700` and any installation token and webhook secret, then run the suite with the same two values in its environment:

```bash
STUDIO_INSTALLATION_TOKEN=local-token STUDIO_WEBHOOK_SECRET=local-secret npm --prefix spec/plugin-protocol/conformance run check -- --extension-url http://127.0.0.1:8000 --host-port 7700
```

## What it checks

1. `GET /plugin.json` serves a manifest that matches [the schema](../manifest.schema.json) and the rules in [the protocol README](../README.md), with `base_url` equal to where it was served.
2. `GET /healthz` answers `{"status":"ok"}` without a token.
3. Every route refuses, with `401` and `invalid_request_token`: no token, an expired token, a token from the future, a token that lives an hour, a token signed by an unknown key, a token signed by another key under the host's key id, an unsigned token, an HS256 token, a token for another extension and a token from another issuer.
4. Every route refuses a valid token without its permission with `403` and `permission_required`; a `GET` route without parameters answers `2xx` to a caller who holds it.
5. The UI module is served as JavaScript to a signed-in caller and refused without a token.
6. Every subscribed event is accepted when signed, and again when delivered twice. The webhook accepts a delivery signed with a retired and the current secret, and refuses with `401` and `invalid_delivery`: no signature, the wrong secret, a changed body, a timestamp more than five minutes old or ahead, and a header id that differs from the body.
7. Every callback accepts a signed `schedule.fired` delivery and refuses one signed with the wrong secret.
8. Every call the extension made to the host carried its installation token.

The suite exits with `0` when every check passes and `1` otherwise, so it can gate a CI job.

## Test vectors

`npm run vectors` regenerates [`../vectors`](../vectors) with a fresh key pair. The private key is discarded, so the files hold only public keys and fixture secrets that guard nothing.

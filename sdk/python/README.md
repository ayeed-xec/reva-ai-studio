# REVA AI Studio extensions in Python

`studio_extension` lets a Python service act as a REVA AI Studio extension. It checks that each request really came from the host, checks each webhook's signature, calls the host API for you, and includes a fake host so you can run everything on your laptop.

You need Python 3.10 or newer. The protocol it implements is in [`spec/plugin-protocol/v1`](../../spec/plugin-protocol/v1/README.md).

## Hello in five minutes

From the repository root:

```bash
python3 -m venv .venv && . .venv/bin/activate
pip install -e sdk/python
cd examples/python-hello
python -m studio_extension.fake_host plugin.json -- python hello.py
```

In a second terminal:

```bash
curl http://127.0.0.1:8790/api/ext/hellopy/greeting
curl -X POST -d '{"title": "Tokenisers"}' http://127.0.0.1:8790/fake/events/labs.published
curl http://127.0.0.1:8790/api/ext/hellopy/greeting
```

The first call answers `"Hello, Asha Rao"` with `"labs_published": 0`; after the event it is `1`. Open `http://127.0.0.1:8790/api/ext/hellopy/hello` in a browser to see the page.

## Writing your own

1. Copy `examples/python-hello`. Change `id`, `name` and `base_url` in `plugin.json`.
2. Declare every page, route, event and schedule in `plugin.json` first; the decorators refuse anything that is not declared.
3. Register handlers:

```python
from studio_extension import Extension

extension = Extension.from_environment("plugin.json")

@extension.route("GET", "/notes/{note_id}")
def note(request):
    return {"note": request.params["note_id"], "for": request.context.user_id}

@extension.event("labs.published")
def lab_published(delivery):
    extension.host.put_value("last_lab", delivery.data)

extension.serve()
```

A handler returns a `dict` or `list` (sent as JSON), a `str` (sent as HTML) or a `Response`. `request.context` holds the verified caller: `user_id`, `persona`, `permissions`, `installation_id`, `request_id`.

`extension.host` is the host API client: `get_value`, `put_value`, `delete_value`, `publish_event`, `get_user`, `get_health`, `get_signing_keys`.

## Using your own web framework

`Extension` is a WSGI application, so any WSGI server runs it. If you prefer Flask, FastAPI or another framework, use the checks directly:

- `TokenVerifier.from_jwks(host_url, extension_id, approved_permissions, jwks).verify(token, now)` returns a `RequestContext` or raises `TokenRejected` with a `code`.
- `WebhookReceiver(secret).verify(headers, body, now)` returns a `Delivery` or raises `WebhookRejected`; `verify` claims the delivery id at once, so a second copy in flight raises `replayed`; call `mark_handled(delivery)` after your handler succeeds and `release(delivery)` if it fails. Ids are kept in memory, so make handlers safe to run twice for one delivery id. `SeenTokens().claim(context, now)` refuses a request token used twice; `Extension` does this for you.

## Fake host

`python -m studio_extension.fake_host plugin.json [--port 8790] [--persona student] [-- command]` serves the host API, signs proxied requests for one test person, and delivers signed webhooks when you `POST /fake/events/<event>` or `POST /fake/schedules/<name>`. With a command after `--` it starts your extension with `STUDIO_HOST_URL`, `STUDIO_INSTALLATION_TOKEN` and `STUDIO_WEBHOOK_SECRET` set; without one it prints them.

## Tests

```bash
pip install -e 'sdk/python[test]'
python -m unittest discover -s sdk/python/tests
```

The tests run the shared conformance vectors in `spec/plugin-protocol/v1/conformance`.

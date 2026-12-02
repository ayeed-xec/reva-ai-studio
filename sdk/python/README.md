# REVA AI Studio extension SDK for Python

Write a REVA AI Studio extension in Python. The SDK implements [plugin protocol v1](../../spec/plugin-protocol/README.md): it checks the request token on every forwarded request and the signature on every delivery, serves the manifest and health check, gives you a typed client for the host API generated from [its OpenAPI document](../../spec/plugin-protocol/host-api.openapi.json), and runs your extension against a fake host on your machine.

Needs Python 3.11 or later.

```bash
uv sync --project sdk/python
```

## Write an extension

An extension is a Starlette app built from an `Extension`. Every route names the permission it needs; the SDK refuses a caller without it before your handler runs.

```python
from pathlib import Path

from starlette.responses import JSONResponse, Response

from reva_studio import DeliveryContext, Extension, Page, Permission, RouteContext

extension = Extension(
    "lab-feedback",
    "Lab feedback",
    "1.0.0",
    permissions=(Permission("lab-feedback.view", "See the ratings of every lab", ("faculty", "admin")),),
    host_permissions=("kv.read", "kv.write", "labs.open"),
)
extension.page(Page("summary", "Lab feedback", "lab-feedback-summary", "lab-feedback.view"))
extension.module("/ui/summary.js", Path(__file__).parent / "ui" / "summary.js")


@extension.route("GET", "/summary", permission="lab-feedback.view")
async def summary(context: RouteContext) -> Response:
    page = await context.host.list_kv_keys(prefix="lab:")
    return JSONResponse({"labs": page["keys"], "asked_by": context.caller.user_id})


@extension.on("labs.lab_published")
async def open_feedback(context: DeliveryContext) -> None:
    await context.host.put_kv_entry(
        f"lab:{context.delivery.data['lab_id']}", {"value": context.delivery.data}
    )
```

Serve it with the settings the admin console gives you at installation (`STUDIO_HOST_URL`, `STUDIO_EXTENSION_URL`, `STUDIO_INSTALLATION_TOKEN`, `STUDIO_WEBHOOK_SECRET`, `PORT`):

```python
import uvicorn

from reva_studio import Settings

settings = Settings.from_environment()
uvicorn.run(extension.asgi(settings), host="0.0.0.0", port=settings.port)
```

Deliveries arrive at least once, so make event handlers idempotent; `context.delivery.id` stays the same across retries.

Without the `Extension` class, use the pieces directly: `RequestTokenVerifier` with a `RemoteKeySet`, `DeliveryVerifier`, and `HostClient`. Each refusal carries the protocol's reason code in `.reason`.

## Run it locally

`reva-studio-dev` starts a fake host, points your extension at it and serves both:

```bash
cd sdk/python/examples && ../.venv/bin/reva-studio-dev lab_feedback.app:extension --persona faculty
```

Then open `http://127.0.0.1:7700/ext/lab-feedback/summary` to see the page as that persona, call `http://127.0.0.1:7700/api/ext/lab-feedback/summary` to call a route (send `Studio-Dev-Persona: student` to act as someone else), and deliver an event with:

```bash
curl -X POST http://127.0.0.1:7700/dev/events/labs.lab_published -d '{"lab_id":"l1","version":1,"title":"Attention from scratch"}'
```

`POST /dev/callbacks/<name>` fires a scheduled callback the same way.

## Test it

`FakeHost` serves the host API in memory, signs request tokens and deliveries, and hands you settings that point an extension at it:

```python
host = FakeHost.start(FakeInstallation("lab-feedback", ("kv.read", "kv.write", "labs.open"), ()))
app = extension.asgi(host.settings_for("http://lab-feedback.test", 8000))
token = host.request_token(FakeCaller("faculty", ("lab-feedback.view",)))
delivery = host.signed_delivery("labs.lab_published", {"lab_id": "l1", "version": 1, "title": "Attention"})
```

[`examples/lab_feedback/test_lab_feedback.py`](examples/lab_feedback/test_lab_feedback.py) drives the example this way.

## Prove it follows the protocol

```bash
npm ci --prefix spec/plugin-protocol/conformance
```

```bash
npm --prefix spec/plugin-protocol/conformance run check -- --launch "cd sdk/python/examples && ../.venv/bin/python -m lab_feedback"
```

## Work on the SDK

```bash
cd sdk/python && uv run ruff check && uv run ruff format --check && uv run mypy && uv run pytest
```

`src/reva_studio/host_api.py` is generated; after changing the OpenAPI document, regenerate it with `uv run python scripts/generate_host_api.py` from `sdk/python`. A test fails while the two disagree.

from __future__ import annotations

import argparse
import html
import importlib
import json
import sys
import uuid
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING, cast

import httpx
import uvicorn
from starlette.responses import HTMLResponse, JSONResponse, Response

from reva_studio.extension import Extension, Page
from reva_studio.fake_host import FakeCaller, FakeHost, FakeInstallation
from reva_studio.tokens import PERSONAS, Persona

if TYPE_CHECKING:
    from collections.abc import Sequence

    from starlette.requests import Request

DEV_USER = "00000000-0000-4000-8000-0000000000de"
FORWARD_TIMEOUT_SECONDS = 30.0
TOKENS_CSS = (
    ":root{--color-ink:#161922;--color-text:#1f2430;--color-muted:#5b6472;--color-line:#e3e5ea;"
    "--color-bg:#ffffff;--color-hover:#eef0f3;--color-action:#c2410c;--color-ok:#1f7a45;--color-ok-bg:#e5f4ea;"
    "--color-warn:#8a4b00;--color-warn-bg:#fff3dc;--color-err:#b42318;--color-err-bg:#fdeceb;"
    "--font-sans:Poppins,Roboto,ui-sans-serif,system-ui,sans-serif;"
    '--font-mono:"JetBrains Mono",ui-monospace,monospace;--radius-box:8px}'
    "body{margin:0;padding:24px;font-family:var(--font-sans);color:var(--color-text);background:var(--color-bg)}"
)
DESCRIPTION = """Run an extension against a fake REVA AI Studio host. Then:
  open  http://127.0.0.1:<host-port>/ext/<id>/<page>      to see a page as the persona
  call  http://127.0.0.1:<host-port>/api/ext/<id>/<path>   to call a route as the persona
  POST  http://127.0.0.1:<host-port>/dev/events/<type>     with the event data to deliver an event
  POST  http://127.0.0.1:<host-port>/dev/callbacks/<name>  with a payload to fire a callback"""


@dataclass(frozen=True)
class Session:
    """The extension the dev runner serves, the fake host, and the persona it acts as."""

    extension: Extension
    host: FakeHost
    extension_url: str
    persona: Persona


def permissions_of(extension: Extension, persona: Persona) -> tuple[str, ...]:
    """The permissions the extension suggests for a persona."""
    return tuple(permission.name for permission in extension.permissions if persona in permission.personas)


def preview(session: Session, page: Page, module: str) -> Response:
    """An HTML page that loads the module and shows the page's element as the persona would see it."""
    extension, persona = session.extension, session.persona
    base = f"/api/ext/{extension.id}"
    user = {"id": DEV_USER, "persona": persona, "permissions": list(permissions_of(extension, persona))}
    studio = {"extensionId": extension.id, "user": user}
    document = f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>{html.escape(f"{page.label}, {extension.name}")}</title>
<style>{TOKENS_CSS}</style>
</head>
<body>
<main id="page"></main>
<script type="module">
const base = {json.dumps(base)};
await import(base + {json.dumps(module)});
const element = document.createElement({json.dumps(page.element)});
element.studio = {{ ...{json.dumps(studio)}, fetch: (path, init) => fetch(base + path, init) }};
document.getElementById('page').append(element);
</script>
</body>
</html>
"""
    return HTMLResponse(document)


async def forward(session: Session, request: Request, path: str) -> Response:
    """Call the extension's route with a request token for the persona."""
    persona = request.headers.get("studio-dev-persona", session.persona)
    if persona not in PERSONAS:
        message = f"Set Studio-Dev-Persona to one of {', '.join(PERSONAS)}."
        return JSONResponse({"code": "unknown_persona", "message": message}, status_code=400)
    caller = FakeCaller(persona, permissions_of(session.extension, persona), DEV_USER)
    headers = {"authorization": f"Bearer {session.host.request_token(caller)}"}
    if "content-type" in request.headers:
        headers["content-type"] = request.headers["content-type"]
    async with httpx.AsyncClient(timeout=FORWARD_TIMEOUT_SECONDS) as client:
        answer = await client.request(
            request.method, f"{session.extension_url}{path}", headers=headers, content=await request.body()
        )
    return Response(
        answer.content, status_code=answer.status_code, media_type=answer.headers.get("content-type")
    )


async def deliver(session: Session, path: str, event_type: str, data: object) -> Response:
    """Sign a delivery as the host would and post it to the extension."""
    payload = cast("dict[str, object]", data) if isinstance(data, dict) else {}
    signed = session.host.signed_delivery(event_type, payload)
    async with httpx.AsyncClient(timeout=FORWARD_TIMEOUT_SECONDS) as client:
        answer = await client.post(
            f"{session.extension_url}{path}", headers=signed.headers, content=signed.body
        )
    return JSONResponse(
        {"delivered": event_type, "to": path, "status": answer.status_code, "answer": answer.text}
    )


async def route(session: Session, request: Request) -> Response | None:
    """The dev runner's answer to a request, or None to let the fake host's API answer it."""
    path, extension = request.url.path, session.extension
    proxied = f"/api/ext/{extension.id}"
    if path.startswith(f"{proxied}/"):
        return await forward(session, request, path.removeprefix(proxied))
    page = next((page for page in extension.pages if path == f"/ext/{extension.id}/{page.path}"), None)
    if page is not None and extension.module_path is not None:
        return preview(session, page, extension.module_path)
    data: object = None
    if request.method == "POST":
        try:
            data = json.loads(await request.body() or b"{}")
        except ValueError:
            data = {}
    event = path.removeprefix("/dev/events/") if path.startswith("/dev/events/") else None
    if event and extension.subscriptions:
        return await deliver(session, extension.webhook_path, event, data)
    name = path.removeprefix("/dev/callbacks/")
    if path.startswith("/dev/callbacks/") and name in extension.callback_paths:
        fired = {"schedule_id": str(uuid.uuid4()), "callback": name, "payload": data or {}}
        return await deliver(session, extension.callback_paths[name], "schedule.fired", fired)
    return None


def load(target: str) -> Extension:
    """The Extension named by module:attribute."""
    module_name, _, attribute = target.partition(":")
    if str(Path.cwd()) not in sys.path:
        sys.path.insert(0, str(Path.cwd()))
    extension = getattr(importlib.import_module(module_name), attribute or "extension", None)
    if not isinstance(extension, Extension):
        raise SystemExit(
            f"{target} does not name an Extension; pass module:attribute, such as app:extension."
        )
    return extension


def main(argv: Sequence[str] | None = None) -> None:
    """Run the extension named on the command line against a fake host."""
    parser = argparse.ArgumentParser(
        prog="reva-studio-dev", description=DESCRIPTION, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("target", help="module:attribute naming the Extension")
    parser.add_argument("--persona", choices=PERSONAS, default="student")
    parser.add_argument("--port", type=int, default=8000)
    parser.add_argument("--host-port", type=int, default=7700)
    arguments = parser.parse_args(argv)
    extension = load(arguments.target)
    persona = cast("Persona", arguments.persona)
    extension_url = f"http://127.0.0.1:{arguments.port}"
    installation = FakeInstallation(extension.id, extension.host_permissions, tuple(extension.callback_paths))

    async def dev_routes(request: Request, host: FakeHost) -> Response | None:
        return await route(Session(extension, host, extension_url, persona), request)

    host = FakeHost.start(installation, arguments.host_port, dev_routes)
    pages = "".join(f"  {host.url}/ext/{extension.id}/{page.path}\n" for page in extension.pages)
    sys.stdout.write(
        f"{extension.name} runs at {extension_url} against a fake host at {host.url}, as a {persona}.\n"
    )
    sys.stdout.write(pages)
    app = extension.asgi(host.settings_for(extension_url, arguments.port))
    uvicorn.run(app, host="127.0.0.1", port=arguments.port, log_level="info")


if __name__ == "__main__":
    main()

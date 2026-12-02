from __future__ import annotations

from typing import TYPE_CHECKING

import httpx
import pytest
from starlette.responses import JSONResponse, Response

from reva_studio import (
    DeliveryContext,
    Extension,
    FakeCaller,
    FakeHost,
    Page,
    Permission,
    RouteContext,
)

if TYPE_CHECKING:
    from pathlib import Path

pytestmark = pytest.mark.anyio

EXTENSION_URL = "http://lab-feedback.test"
VIEW = "lab-feedback.view"


def build(module: Path, seen: list[str]) -> Extension:
    extension = Extension(
        "lab-feedback",
        "Lab feedback",
        "1.0.0",
        permissions=(Permission(VIEW, "See feedback", ("faculty",)),),
        host_permissions=("kv.read",),
    )

    @extension.route("GET", "/labs/{lab_id}", permission=VIEW)
    async def lab(context: RouteContext) -> Response:
        return JSONResponse({"lab": context.params["lab_id"], "persona": context.caller.persona})

    @extension.route("GET", "/broken", permission=VIEW)
    async def broken(_context: RouteContext) -> Response:
        raise RuntimeError("the store is unreachable")

    @extension.on("labs.lab_published")
    async def published(context: DeliveryContext) -> None:
        seen.append(str(context.delivery.data["title"]))

    @extension.callback("nightly-digest", "/callbacks/nightly-digest")
    async def nightly(context: DeliveryContext) -> None:
        seen.append(context.delivery.type)

    extension.page(Page("summary", "Feedback", "lab-feedback-summary", VIEW))
    extension.module("/ui/summary.js", module)
    return extension


@pytest.fixture
def module(tmp_path: Path) -> Path:
    source = tmp_path / "summary.js"
    source.write_text("customElements.define('lab-feedback-summary', class extends HTMLElement {});\n")
    return source


def client_for(extension: Extension, host: FakeHost) -> httpx.AsyncClient:
    app = extension.asgi(host.settings_for(EXTENSION_URL, 8000))
    return httpx.AsyncClient(transport=httpx.ASGITransport(app=app), base_url=EXTENSION_URL)


def bearer(host: FakeHost, permissions: tuple[str, ...]) -> dict[str, str]:
    return {"authorization": f"Bearer {host.request_token(FakeCaller('faculty', permissions))}"}


async def test_serves_its_manifest_and_health(host: FakeHost, module: Path) -> None:
    async with client_for(build(module, []), host) as client:
        manifest = (await client.get("/plugin.json")).json()
        health = (await client.get("/healthz")).json()

    assert manifest["base_url"] == EXTENSION_URL
    assert manifest["routes"] == [
        {"method": "GET", "path": "/labs/{lab_id}", "permission": VIEW},
        {"method": "GET", "path": "/broken", "permission": VIEW},
    ]
    assert manifest["webhook"] == {"path": "/webhooks/studio", "events": ["labs.lab_published"]}
    assert manifest["ui"] == {"module": "/ui/summary.js"}
    assert health == {"status": "ok"}


async def test_answers_a_caller_who_holds_the_route_permission(host: FakeHost, module: Path) -> None:
    async with client_for(build(module, []), host) as client:
        answer = await client.get("/labs/attention", headers=bearer(host, (VIEW,)))

    assert answer.json() == {"lab": "attention", "persona": "faculty"}


async def test_refuses_a_request_without_a_token(host: FakeHost, module: Path) -> None:
    async with client_for(build(module, []), host) as client:
        answer = await client.get("/labs/attention")

    assert answer.status_code == 401
    assert answer.json()["code"] == "invalid_request_token"


async def test_refuses_a_caller_without_the_route_permission(host: FakeHost, module: Path) -> None:
    async with client_for(build(module, []), host) as client:
        answer = await client.get("/labs/attention", headers=bearer(host, ()))

    assert answer.status_code == 403
    assert answer.json()["code"] == "permission_required"


async def test_answers_an_unknown_path_with_not_found(host: FakeHost, module: Path) -> None:
    async with client_for(build(module, []), host) as client:
        answer = await client.get("/nowhere", headers=bearer(host, (VIEW,)))

    assert answer.status_code == 404


async def test_hides_a_handler_failure_behind_a_plain_message(host: FakeHost, module: Path) -> None:
    async with client_for(build(module, []), host) as client:
        answer = await client.get("/broken", headers=bearer(host, (VIEW,)))

    assert answer.status_code == 500
    assert answer.json()["code"] == "extension_failed"
    assert "unreachable" not in answer.text


async def test_serves_the_page_module_only_to_a_signed_in_caller(host: FakeHost, module: Path) -> None:
    async with client_for(build(module, []), host) as client:
        served = await client.get("/ui/summary.js", headers=bearer(host, ()))
        refused = await client.get("/ui/summary.js")

    assert served.headers["content-type"].startswith("text/javascript")
    assert refused.status_code == 401


async def test_hands_a_signed_event_to_its_handler(host: FakeHost, module: Path) -> None:
    seen: list[str] = []
    delivery = host.signed_delivery("labs.lab_published", {"title": "Attention from scratch"})
    async with client_for(build(module, seen), host) as client:
        answer = await client.post("/webhooks/studio", headers=delivery.headers, content=delivery.body)

    assert answer.status_code == 204
    assert seen == ["Attention from scratch"]


async def test_refuses_an_event_signed_with_another_secret(host: FakeHost, module: Path) -> None:
    seen: list[str] = []
    delivery = host.signed_delivery("labs.lab_published", {"title": "Attention from scratch"})
    forged = {**delivery.headers, "studio-delivery-signature": "v1=" + "0" * 64}
    async with client_for(build(module, seen), host) as client:
        answer = await client.post("/webhooks/studio", headers=forged, content=delivery.body)

    assert answer.status_code == 401
    assert answer.json()["code"] == "invalid_delivery"
    assert seen == []


async def test_runs_a_callback_when_its_schedule_fires(host: FakeHost, module: Path) -> None:
    seen: list[str] = []
    fired = host.signed_delivery("schedule.fired", {"callback": "nightly-digest", "payload": {}})
    async with client_for(build(module, seen), host) as client:
        answer = await client.post("/callbacks/nightly-digest", headers=fired.headers, content=fired.body)

    assert answer.status_code == 204
    assert seen == ["schedule.fired"]


def test_refuses_a_route_whose_permission_it_does_not_define() -> None:
    extension = Extension("lab-feedback", "Lab feedback", "1.0.0", permissions=())

    with pytest.raises(ValueError, match="does not define"):
        extension.route("GET", "/summary", permission=VIEW)

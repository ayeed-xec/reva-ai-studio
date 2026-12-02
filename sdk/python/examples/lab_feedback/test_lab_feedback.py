from __future__ import annotations

from typing import TYPE_CHECKING

import httpx
import pytest

from lab_feedback.app import GIVE, VIEW, extension
from reva_studio import FakeCaller, FakeHost, FakeInstallation

if TYPE_CHECKING:
    from collections.abc import AsyncIterator

    from reva_studio import Persona

pytestmark = pytest.mark.anyio

EXTENSION_URL = "http://lab-feedback.test"
LAB = "2b7e4c1a-5d3f-4e8b-9a6c-1f0e2d3c4b5a"


@pytest.fixture
def anyio_backend() -> str:
    return "asyncio"


@pytest.fixture
async def setup() -> AsyncIterator[tuple[FakeHost, httpx.AsyncClient]]:
    host = FakeHost.start(FakeInstallation("lab-feedback", extension.host_permissions, ()))
    app = extension.asgi(host.settings_for(EXTENSION_URL, 8000))
    async with httpx.AsyncClient(transport=httpx.ASGITransport(app=app), base_url=EXTENSION_URL) as client:
        yield host, client
    host.close()


def as_caller(host: FakeHost, persona: Persona, permission: str) -> dict[str, str]:
    caller = FakeCaller(persona, (permission,))
    return {"authorization": f"Bearer {host.request_token(caller)}"}


async def publish(host: FakeHost, client: httpx.AsyncClient, version: int) -> None:
    delivery = host.signed_delivery(
        "labs.lab_published", {"lab_id": LAB, "version": version, "title": "Attention from scratch"}
    )
    answer = await client.post("/webhooks/studio", headers=delivery.headers, content=delivery.body)
    assert answer.status_code == 204


async def test_averages_the_ratings_of_a_published_lab(setup: tuple[FakeHost, httpx.AsyncClient]) -> None:
    host, client = setup
    await publish(host, client, 1)
    for rating in (4, 5):
        answer = await client.post(
            f"/labs/{LAB}/responses",
            json={"rating": rating, "comment": "Clear steps"},
            headers=as_caller(host, "student", GIVE),
        )
        assert answer.status_code == 201
    await publish(host, client, 2)

    summary = (await client.get("/summary", headers=as_caller(host, "faculty", VIEW))).json()

    assert summary == {
        "labs": [
            {
                "lab_id": LAB,
                "title": "Attention from scratch",
                "version": 2,
                "responses": 2,
                "average_rating": 4.5,
                "latest_comment": "Clear steps",
            }
        ]
    }


async def test_shows_no_labs_before_any_is_published(setup: tuple[FakeHost, httpx.AsyncClient]) -> None:
    host, client = setup

    summary = (await client.get("/summary", headers=as_caller(host, "faculty", VIEW))).json()

    assert summary == {"labs": []}


async def test_refuses_a_rating_for_a_lab_that_was_not_published(
    setup: tuple[FakeHost, httpx.AsyncClient],
) -> None:
    host, client = setup

    answer = await client.post(
        f"/labs/{LAB}/responses", json={"rating": 3}, headers=as_caller(host, "student", GIVE)
    )

    assert answer.status_code == 404
    assert answer.json()["code"] == "lab_not_published"


async def test_refuses_a_rating_outside_one_to_five(setup: tuple[FakeHost, httpx.AsyncClient]) -> None:
    host, client = setup
    await publish(host, client, 1)

    answer = await client.post(
        f"/labs/{LAB}/responses", json={"rating": 6}, headers=as_caller(host, "student", GIVE)
    )

    assert answer.status_code == 422


async def test_keeps_ratings_from_a_student_who_cannot_view_them(
    setup: tuple[FakeHost, httpx.AsyncClient],
) -> None:
    host, client = setup

    answer = await client.get("/summary", headers=as_caller(host, "student", GIVE))

    assert answer.status_code == 403

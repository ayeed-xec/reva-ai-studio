from __future__ import annotations

from typing import TYPE_CHECKING

import pytest

from reva_studio import FakeCaller, FakeHost, FakeInstallation, RemoteKeySet, RequestTokenVerifier

if TYPE_CHECKING:
    from starlette.requests import Request
    from starlette.responses import Response

pytestmark = pytest.mark.anyio


class Clock:
    def __init__(self) -> None:
        self.seconds = 1000.0

    def __call__(self) -> float:
        return self.seconds


async def test_fetches_the_key_set_again_only_after_thirty_seconds() -> None:
    fetches: list[str] = []

    async def count(request: Request, _host: FakeHost) -> Response | None:
        if request.url.path == "/.well-known/jwks.json":
            fetches.append(request.url.path)
        return None

    host = FakeHost.start(FakeInstallation("lab-feedback", (), ()), extension=count)
    clock = Clock()
    keys = RemoteKeySet(f"{host.url}/.well-known/jwks.json", clock)
    try:
        assert await keys.key("invented-1") is None
        assert await keys.key("invented-2") is None
        clock.seconds += 30
        assert await keys.key("invented-3") is None
    finally:
        host.close()

    assert len(fetches) == 2


async def test_verifies_a_token_with_the_key_set_it_fetched() -> None:
    host = FakeHost.start(FakeInstallation("lab-feedback", (), ()))
    try:
        verifier = RequestTokenVerifier(
            host.url, "lab-feedback", RemoteKeySet(f"{host.url}/.well-known/jwks.json")
        )
        token = host.request_token(FakeCaller("faculty", ("lab-feedback.view",)), now=1_800_000_000)

        caller = await verifier.verify(token, 1_800_000_000)
    finally:
        host.close()

    assert caller.holds("lab-feedback.view")
    assert not caller.holds("lab-feedback.give")

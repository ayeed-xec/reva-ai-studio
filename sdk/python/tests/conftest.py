from __future__ import annotations

import json
from pathlib import Path
from typing import TYPE_CHECKING, cast

import pytest

from reva_studio import FakeHost, FakeInstallation

if TYPE_CHECKING:
    from collections.abc import Iterator

VECTORS = Path(__file__).resolve().parents[3] / "spec" / "plugin-protocol" / "vectors"


def vectors(name: str) -> dict[str, object]:
    return cast("dict[str, object]", json.loads((VECTORS / name).read_text()))


@pytest.fixture
def anyio_backend() -> str:
    return "asyncio"


@pytest.fixture
def host() -> Iterator[FakeHost]:
    installation = FakeInstallation(
        "lab-feedback", ("kv.read", "kv.write", "schedules.manage", "events.publish"), ("nightly-digest",)
    )
    fake = FakeHost.start(installation)
    yield fake
    fake.close()

from __future__ import annotations

from generate_host_api import TARGET, render


def test_host_api_module_matches_the_openapi_document() -> None:
    assert TARGET.read_text() == render()

from __future__ import annotations

from typing import cast

import pytest
from conftest import vectors

from reva_studio import DeliveryError, DeliveryVerifier, RequestTokenError, RequestTokenVerifier, StaticKeySet

TOKENS = vectors("request-tokens.json")
DELIVERIES = vectors("deliveries.json")
TOKEN_CASES = cast("list[dict[str, object]]", TOKENS["cases"])
DELIVERY_CASES = cast("list[dict[str, object]]", DELIVERIES["cases"])

pytestmark = pytest.mark.anyio


@pytest.mark.parametrize("case", TOKEN_CASES, ids=[str(case["name"]) for case in TOKEN_CASES])
async def test_request_token_vector(case: dict[str, object]) -> None:
    verifier = RequestTokenVerifier(
        str(TOKENS["issuer"]), str(TOKENS["audience"]), StaticKeySet(TOKENS["jwks"])
    )
    now = cast("int", TOKENS["now"])
    if case["reason"] is None:
        claims = cast("dict[str, object]", case["claims"])
        caller = await verifier.verify(str(case["token"]), now)
        assert (caller.user_id, caller.persona, caller.request_id) == (
            claims["sub"],
            claims["persona"],
            claims["request_id"],
        )
        assert list(caller.permissions) == claims["permissions"]
    else:
        with pytest.raises(RequestTokenError) as refused:
            await verifier.verify(str(case["token"]), now)
        assert refused.value.reason == case["reason"]


@pytest.mark.parametrize("case", DELIVERY_CASES, ids=[str(case["name"]) for case in DELIVERY_CASES])
def test_delivery_vector(case: dict[str, object]) -> None:
    verifier = DeliveryVerifier(cast("list[str]", DELIVERIES["secrets"]))
    headers = cast("dict[str, str]", case["headers"])
    body = str(case["body"]).encode()
    now = cast("int", DELIVERIES["now"])
    if case["reason"] is None:
        delivery = verifier.verify(headers, body, now)
        assert delivery.id == headers["studio-delivery-id"]
    else:
        with pytest.raises(DeliveryError) as refused:
            verifier.verify(headers, body, now)
        assert refused.value.reason == case["reason"]


def test_delivery_headers_are_matched_without_regard_to_case() -> None:
    case = DELIVERY_CASES[0]
    headers = {name.title(): value for name, value in cast("dict[str, str]", case["headers"]).items()}
    verifier = DeliveryVerifier(cast("list[str]", DELIVERIES["secrets"]))

    delivery = verifier.verify(headers, str(case["body"]).encode(), cast("int", DELIVERIES["now"]))

    assert delivery.type == "labs.lab_published"

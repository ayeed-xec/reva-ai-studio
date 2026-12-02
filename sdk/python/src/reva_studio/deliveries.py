from __future__ import annotations

import hashlib
import hmac
import json
import re
from dataclasses import dataclass
from typing import TYPE_CHECKING, Literal, cast

if TYPE_CHECKING:
    from collections.abc import Mapping, Sequence

REPLAY_WINDOW_SECONDS = 300
TIMESTAMP = re.compile(r"^-?[0-9]+$")
V1_SIGNATURE = re.compile(r"^v1=([0-9a-f]{64})$")
ID_HEADER = "studio-delivery-id"
TIMESTAMP_HEADER = "studio-delivery-timestamp"
SIGNATURE_HEADER = "studio-delivery-signature"

DeliveryFailure = Literal[
    "missing_header",
    "malformed_timestamp",
    "timestamp_out_of_range",
    "bad_signature",
    "malformed_body",
    "id_mismatch",
]


class DeliveryError(Exception):
    """A delivery the extension must refuse, with the protocol's reason code."""

    def __init__(self, reason: DeliveryFailure, message: str) -> None:
        super().__init__(message)
        self.reason: DeliveryFailure = reason


@dataclass(frozen=True)
class Delivery:
    """A verified event or scheduled callback from the host."""

    id: str
    type: str
    occurred_at: str
    data: Mapping[str, object]


def _mac(secret: str, timestamp: str, body: bytes) -> bytes:
    return hmac.new(secret.encode(), timestamp.encode() + b"." + body, hashlib.sha256).digest()


def sign_delivery(secrets: Sequence[str], delivery_id: str, timestamp: int, body: bytes) -> dict[str, str]:
    """The headers that sign a delivery body with each secret."""
    stamp = str(timestamp)
    signatures = " ".join(f"v1={_mac(secret, stamp, body).hex()}" for secret in secrets)
    return {
        "content-type": "application/json",
        ID_HEADER: delivery_id,
        TIMESTAMP_HEADER: stamp,
        SIGNATURE_HEADER: signatures,
    }


def _parse_body(body: bytes) -> Delivery:
    try:
        value: object = json.loads(body)
    except ValueError as error:
        raise DeliveryError("malformed_body", "The delivery body is not JSON.") from error
    if not isinstance(value, dict):
        raise DeliveryError("malformed_body", "The delivery body is not a JSON object.")
    fields = cast("dict[str, object]", value)
    delivery_id, kind, occurred_at, data = (
        fields.get("id"),
        fields.get("type"),
        fields.get("occurred_at"),
        fields.get("data"),
    )
    if not (
        isinstance(delivery_id, str)
        and isinstance(kind, str)
        and isinstance(occurred_at, str)
        and isinstance(data, dict)
    ):
        message = "The delivery body needs string id, type and occurred_at and an object data."
        raise DeliveryError("malformed_body", message)
    return Delivery(id=delivery_id, type=kind, occurred_at=occurred_at, data=cast("dict[str, object]", data))


class DeliveryVerifier:
    """Checks the signature, age and shape of a delivery from the host."""

    def __init__(self, secrets: Sequence[str]) -> None:
        self._secrets = tuple(secrets)

    def verify(self, headers: Mapping[str, str], body: bytes, now: int) -> Delivery:
        """The delivery, or DeliveryError with the reason it is refused."""
        lowered = {name.lower(): value for name, value in headers.items()}
        delivery_id = lowered.get(ID_HEADER)
        timestamp = lowered.get(TIMESTAMP_HEADER)
        signatures = lowered.get(SIGNATURE_HEADER)
        if delivery_id is None or timestamp is None or signatures is None:
            message = "The delivery lacks the Studio-Delivery-Id, -Timestamp or -Signature header."
            raise DeliveryError("missing_header", message)
        if not TIMESTAMP.match(timestamp):
            raise DeliveryError(
                "malformed_timestamp", "The delivery timestamp is not a whole number of seconds."
            )
        if abs(now - int(timestamp)) > REPLAY_WINDOW_SECONDS:
            message = (
                "The delivery was signed more than five minutes from now; "
                "check that the extension clock follows NTP."
            )
            raise DeliveryError("timestamp_out_of_range", message)
        if not self._signed_with_our_secret(timestamp, signatures, body):
            message = "No delivery signature matches the webhook secret; check STUDIO_WEBHOOK_SECRET."
            raise DeliveryError("bad_signature", message)
        delivery = _parse_body(body)
        if delivery.id != delivery_id:
            raise DeliveryError(
                "id_mismatch", "The Studio-Delivery-Id header differs from the id in the body."
            )
        return delivery

    def _signed_with_our_secret(self, timestamp: str, header: str, body: bytes) -> bool:
        offered = [match.group(1) for match in map(V1_SIGNATURE.match, header.split(" ")) if match]
        expected = [_mac(secret, timestamp, body).hex() for secret in self._secrets]
        return any(hmac.compare_digest(signature, ours) for signature in offered for ours in expected)

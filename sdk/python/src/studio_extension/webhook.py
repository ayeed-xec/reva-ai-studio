import hashlib
import hmac
import json
import re
import threading
from collections.abc import Mapping
from dataclasses import dataclass

TOLERANCE_SECONDS = 300
TIMESTAMP_HEADER = "Studio-Webhook-Timestamp"
SIGNATURE_HEADER = "Studio-Webhook-Signature"
SIGNATURE_ENTRY = re.compile(r"^v1=[0-9a-f]{64}$")
ENVELOPE_STRINGS = ("id", "type", "occurred_at", "installation_id")


class WebhookRejected(Exception):
    def __init__(self, code: str):
        super().__init__(f"The webhook was rejected: {code}.")
        self.code = code


@dataclass(frozen=True)
class Delivery:
    id: str
    type: str
    occurred_at: str
    installation_id: str
    data: dict
    timestamp: int


def webhook_signature(secret: str, timestamp: int, body: bytes) -> str:
    signed_payload = str(timestamp).encode() + b"." + body
    return "v1=" + hmac.new(secret.encode(), signed_payload, hashlib.sha256).hexdigest()


class WebhookReceiver:
    def __init__(self, secret: str):
        self._secret = secret
        self._handled: dict[str, int] = {}
        self._lock = threading.Lock()

    def verify(self, headers: Mapping[str, str], body: bytes, now: int) -> Delivery:
        lowered = {name.lower(): value for name, value in headers.items()}
        timestamp_text = lowered.get(TIMESTAMP_HEADER.lower())
        signature_text = lowered.get(SIGNATURE_HEADER.lower())
        if timestamp_text is None or signature_text is None:
            raise WebhookRejected("missing_header")
        entries = [entry.strip() for entry in signature_text.split(",")]
        candidates = [entry for entry in entries if SIGNATURE_ENTRY.match(entry)]
        if not timestamp_text.isascii() or not timestamp_text.isdigit() or not candidates:
            raise WebhookRejected("malformed_header")
        timestamp = int(timestamp_text)
        if abs(now - timestamp) > TOLERANCE_SECONDS:
            raise WebhookRejected("timestamp_outside_tolerance")
        expected = webhook_signature(self._secret, timestamp, body)
        if not any(hmac.compare_digest(expected, candidate) for candidate in candidates):
            raise WebhookRejected("bad_signature")
        delivery = parse_envelope(body, timestamp)
        with self._lock:
            self._handled = {key: expiry for key, expiry in self._handled.items() if expiry >= now}
            if delivery.id in self._handled:
                raise WebhookRejected("replayed")
            self._handled[delivery.id] = timestamp + TOLERANCE_SECONDS
        return delivery

    def release(self, delivery: Delivery) -> None:
        with self._lock:
            self._handled.pop(delivery.id, None)

    def mark_handled(self, delivery: Delivery) -> None:
        with self._lock:
            self._handled[delivery.id] = delivery.timestamp + TOLERANCE_SECONDS


def parse_envelope(body: bytes, timestamp: int) -> Delivery:
    try:
        envelope = json.loads(body)
    except (UnicodeDecodeError, json.JSONDecodeError):
        raise WebhookRejected("malformed_body") from None
    if not isinstance(envelope, dict) or not isinstance(envelope.get("data"), dict):
        raise WebhookRejected("malformed_body")
    if not all(isinstance(envelope.get(name), str) for name in ENVELOPE_STRINGS):
        raise WebhookRejected("malformed_body")
    return Delivery(
        id=envelope["id"],
        type=envelope["type"],
        occurred_at=envelope["occurred_at"],
        installation_id=envelope["installation_id"],
        data=envelope["data"],
        timestamp=timestamp,
    )

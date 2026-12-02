from __future__ import annotations

import asyncio
import base64
import binascii
import json
import re
import time
from dataclasses import dataclass
from typing import TYPE_CHECKING, Literal, Protocol, cast, get_args

import httpx
from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey

if TYPE_CHECKING:
    from collections.abc import Callable, Mapping

Persona = Literal["student", "faculty", "researcher", "admin"]
PERSONAS: tuple[Persona, ...] = get_args(Persona)

TokenFailure = Literal[
    "malformed",
    "unsupported_algorithm",
    "unknown_key",
    "bad_signature",
    "wrong_issuer",
    "wrong_audience",
    "invalid_claims",
    "lifetime_too_long",
    "not_yet_valid",
    "expired",
]

LEEWAY_SECONDS = 10
MAX_LIFETIME_SECONDS = 60
REFETCH_INTERVAL_SECONDS = 30.0
FETCH_TIMEOUT_SECONDS = 5.0
TOKEN_SEGMENTS = 3
SEGMENT = re.compile(r"^[A-Za-z0-9_-]*$")


class RequestTokenError(Exception):
    """A request token the extension must refuse, with the protocol's reason code."""

    def __init__(self, reason: TokenFailure, message: str) -> None:
        super().__init__(message)
        self.reason: TokenFailure = reason


@dataclass(frozen=True)
class Caller:
    """The signed-in person a verified request token names."""

    user_id: str
    persona: Persona
    permissions: tuple[str, ...]
    request_id: str

    def holds(self, permission: str) -> bool:
        """Whether the caller holds the named permission."""
        return permission in self.permissions


class KeySource(Protocol):
    """Where a verifier finds the host's public key for a key id."""

    async def key(self, kid: str) -> Ed25519PublicKey | None:
        """The key published under the id, if any."""
        ...


def _decode(segment: str) -> bytes:
    return base64.urlsafe_b64decode(segment + "=" * (-len(segment) % 4))


def _import_keys(document: object) -> dict[str, Ed25519PublicKey]:
    keys = document.get("keys") if isinstance(document, dict) else None
    imported: dict[str, Ed25519PublicKey] = {}
    for jwk in keys if isinstance(keys, list) else []:
        if not isinstance(jwk, dict) or jwk.get("kty") != "OKP" or jwk.get("crv") != "Ed25519":
            continue
        kid, x = jwk.get("kid"), jwk.get("x")
        if isinstance(kid, str) and isinstance(x, str) and SEGMENT.match(x):
            try:
                imported[kid] = Ed25519PublicKey.from_public_bytes(_decode(x))
            except (ValueError, binascii.Error):
                continue
    return imported


class StaticKeySet:
    """A fixed key set, for tests and for hosts whose keys never change."""

    def __init__(self, jwks: object) -> None:
        self._keys = _import_keys(jwks)

    async def key(self, kid: str) -> Ed25519PublicKey | None:
        """The key published under the id, if any."""
        return self._keys.get(kid)


class RemoteKeySet:
    """The host's key set, fetched again on an unknown key id at most every 30 seconds."""

    def __init__(self, url: str, clock: Callable[[], float] = time.monotonic) -> None:
        self._url = url
        self._clock = clock
        self._keys: dict[str, Ed25519PublicKey] = {}
        self._fetched_at: float | None = None
        self._lock = asyncio.Lock()

    async def key(self, kid: str) -> Ed25519PublicKey | None:
        """The key published under the id, fetching the set again when allowed."""
        if kid in self._keys:
            return self._keys[kid]
        async with self._lock:
            due = self._fetched_at is None or self._clock() - self._fetched_at >= REFETCH_INTERVAL_SECONDS
            if kid not in self._keys and due:
                await self._refresh()
        return self._keys.get(kid)

    async def _refresh(self) -> None:
        self._fetched_at = self._clock()
        try:
            async with httpx.AsyncClient(timeout=FETCH_TIMEOUT_SECONDS) as client:
                response = await client.get(self._url)
        except httpx.HTTPError as error:
            message = (
                f"The host key set at {self._url} could not be fetched ({error}); check STUDIO_HOST_URL."
            )
            raise RequestTokenError("unknown_key", message) from error
        if response.status_code != httpx.codes.OK:
            message = (
                f"The host key set at {self._url} answered {response.status_code}; check STUDIO_HOST_URL."
            )
            raise RequestTokenError("unknown_key", message)
        self._keys = _import_keys(response.json())


def _json_segment(segment: str) -> dict[str, object]:
    if not segment or not SEGMENT.match(segment):
        raise RequestTokenError("malformed", "The request token is not three base64url segments.")
    try:
        value: object = json.loads(_decode(segment))
    except (ValueError, binascii.Error) as error:
        raise RequestTokenError("malformed", "The request token header or claims are not JSON.") from error
    if not isinstance(value, dict):
        raise RequestTokenError("malformed", "The request token header or claims are not JSON objects.")
    return cast("dict[str, object]", value)


def _signature_matches(signing_input: str, signature: str, key: Ed25519PublicKey) -> bool:
    if not SEGMENT.match(signature):
        return False
    try:
        key.verify(_decode(signature), signing_input.encode())
    except (InvalidSignature, ValueError, binascii.Error):
        return False
    return True


def _is_integer(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _non_empty(value: object) -> bool:
    return isinstance(value, str) and value != ""


def _caller(claims: Mapping[str, object]) -> tuple[Caller, int, int]:
    iat, exp = claims.get("iat"), claims.get("exp")
    sub, request_id = claims.get("sub"), claims.get("request_id")
    persona, permissions = claims.get("persona"), claims.get("permissions")
    if not (
        _is_integer(iat)
        and _is_integer(exp)
        and _non_empty(sub)
        and _non_empty(request_id)
        and persona in PERSONAS
        and isinstance(permissions, list)
        and all(isinstance(permission, str) for permission in permissions)
    ):
        message = (
            "The request token lacks sub, persona, permissions, request_id, iat or exp "
            "in the protocol v1 form."
        )
        raise RequestTokenError("invalid_claims", message)
    caller = Caller(
        user_id=cast("str", sub),
        persona=persona,
        permissions=tuple(cast("list[str]", permissions)),
        request_id=cast("str", request_id),
    )
    return caller, cast("int", iat), cast("int", exp)


class RequestTokenVerifier:
    """Checks the token the host signs on every request it forwards to the extension."""

    def __init__(self, issuer: str, audience: str, keys: KeySource) -> None:
        self._issuer = issuer
        self._audience = audience
        self._keys = keys

    async def verify(self, token: str, now: int) -> Caller:
        """The caller the token names, or RequestTokenError with the reason it is refused."""
        segments = token.split(".")
        if len(segments) != TOKEN_SEGMENTS:
            raise RequestTokenError("malformed", "The request token is not three base64url segments.")
        encoded_header, encoded_claims, signature = segments
        header = _json_segment(encoded_header)
        claims = _json_segment(encoded_claims)
        if header.get("alg") != "EdDSA":
            message = f"The request token is signed with {header.get('alg')}; only EdDSA is accepted."
            raise RequestTokenError("unsupported_algorithm", message)
        kid = header.get("kid")
        if not isinstance(kid, str) or not kid:
            raise RequestTokenError("malformed", "The request token does not name its signing key.")
        key = await self._keys.key(kid)
        if key is None:
            message = f"The request token is signed with key {kid}, which the host does not publish."
            raise RequestTokenError("unknown_key", message)
        if not _signature_matches(f"{encoded_header}.{encoded_claims}", signature, key):
            raise RequestTokenError(
                "bad_signature", "The request token's signature does not match the host key."
            )
        return self._check_claims(claims, now)

    def _check_claims(self, claims: Mapping[str, object], now: int) -> Caller:
        if claims.get("iss") != self._issuer:
            issuer = claims.get("iss")
            message = f"The request token was issued by {issuer}, not {self._issuer}; check STUDIO_HOST_URL."
            raise RequestTokenError("wrong_issuer", message)
        if claims.get("aud") != self._audience:
            message = f"The request token is for {json.dumps(claims.get('aud'))}, not {self._audience}."
            raise RequestTokenError("wrong_audience", message)
        caller, issued_at, expires_at = _caller(claims)
        lifetime = expires_at - issued_at
        if not 1 <= lifetime <= MAX_LIFETIME_SECONDS:
            message = f"The request token lives {lifetime} seconds; the limit is 60."
            raise RequestTokenError("lifetime_too_long", message)
        if issued_at > now + LEEWAY_SECONDS:
            message = (
                "The request token was issued in the future; check that the extension clock follows NTP."
            )
            raise RequestTokenError("not_yet_valid", message)
        if expires_at < now - LEEWAY_SECONDS:
            raise RequestTokenError("expired", "The request token has expired. Retry the request.")
        return caller

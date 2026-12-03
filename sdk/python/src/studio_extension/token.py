import base64
import binascii
import json
import re
import threading
from dataclasses import dataclass

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey, Ed25519PublicKey

LEEWAY_SECONDS = 5
MAX_LIFETIME_SECONDS = 60
PERSONAS = frozenset({"student", "faculty", "researcher", "admin"})
CLAIM_TYPES = {
    "iss": str,
    "aud": str,
    "sub": str,
    "installation_id": str,
    "persona": str,
    "permissions": list,
    "jti": str,
    "iat": int,
    "exp": int,
}
SEGMENT = re.compile(r"^[A-Za-z0-9_-]+$")


class TokenRejected(Exception):
    def __init__(self, code: str):
        super().__init__(f"The request token was rejected: {code}.")
        self.code = code


@dataclass(frozen=True)
class RequestContext:
    user_id: str
    installation_id: str
    persona: str
    permissions: frozenset[str]
    request_id: str
    expires_at: int

    def holds(self, permission: str) -> bool:
        return permission in self.permissions


class SeenTokens:
    def __init__(self):
        self._seen: dict[str, int] = {}
        self._lock = threading.Lock()

    def claim(self, context: RequestContext, now: int) -> None:
        with self._lock:
            self._seen = {key: expiry for key, expiry in self._seen.items() if expiry >= now}
            if context.request_id in self._seen:
                raise TokenRejected("replayed")
            self._seen[context.request_id] = context.expires_at + LEEWAY_SECONDS


@dataclass(frozen=True)
class TokenVerifier:
    issuer: str
    audience: str
    approved_permissions: frozenset[str]
    keys: dict[str, Ed25519PublicKey]

    @classmethod
    def from_jwks(cls, issuer: str, audience: str, approved_permissions, jwks: dict) -> "TokenVerifier":
        keys = {
            key["kid"]: Ed25519PublicKey.from_public_bytes(decode_segment(key["x"]))
            for key in jwks.get("keys", [])
            if key.get("kty") == "OKP" and key.get("crv") == "Ed25519" and "kid" in key
        }
        return cls(issuer, audience, frozenset(approved_permissions), keys)

    def verify(self, token: str, now: int) -> RequestContext:
        segments = token.split(".")
        if len(segments) != 3 or not all(SEGMENT.match(segment) for segment in segments):
            raise TokenRejected("malformed")
        header = decode_json(segments[0])
        if header.get("alg") != "EdDSA":
            raise TokenRejected("unsupported_algorithm")
        key = self.keys.get(header.get("kid"))
        if key is None:
            raise TokenRejected("unknown_key")
        try:
            key.verify(decode_segment(segments[2]), f"{segments[0]}.{segments[1]}".encode())
        except InvalidSignature:
            raise TokenRejected("bad_signature") from None
        claims = well_formed_claims(decode_json(segments[1]))
        self.check_claims(claims, now)
        return RequestContext(
            user_id=claims["sub"],
            installation_id=claims["installation_id"],
            persona=claims["persona"],
            permissions=frozenset(claims["permissions"]),
            request_id=claims["jti"],
            expires_at=claims["exp"],
        )

    def check_claims(self, claims: dict, now: int) -> None:
        if claims["iss"] != self.issuer:
            raise TokenRejected("wrong_issuer")
        if claims["aud"] != self.audience:
            raise TokenRejected("wrong_audience")
        if now >= claims["exp"] + LEEWAY_SECONDS:
            raise TokenRejected("expired")
        if claims["iat"] > now + LEEWAY_SECONDS:
            raise TokenRejected("not_yet_valid")
        if claims["exp"] - claims["iat"] > MAX_LIFETIME_SECONDS:
            raise TokenRejected("lifetime_too_long")
        if not set(claims["permissions"]) <= self.approved_permissions:
            raise TokenRejected("permission_not_approved")


def well_formed_claims(claims: dict) -> dict:
    for name, kind in CLAIM_TYPES.items():
        value = claims.get(name)
        if not isinstance(value, kind) or isinstance(value, bool):
            raise TokenRejected("malformed")
    if claims["persona"] not in PERSONAS or claims["exp"] <= claims["iat"]:
        raise TokenRejected("malformed")
    if not all(isinstance(permission, str) for permission in claims["permissions"]):
        raise TokenRejected("malformed")
    return claims


def decode_segment(segment: str) -> bytes:
    try:
        return base64.urlsafe_b64decode(segment + "=" * (-len(segment) % 4))
    except (binascii.Error, ValueError):
        raise TokenRejected("malformed") from None


def decode_json(segment: str) -> dict:
    try:
        value = json.loads(decode_segment(segment))
    except (UnicodeDecodeError, json.JSONDecodeError):
        raise TokenRejected("malformed") from None
    if not isinstance(value, dict):
        raise TokenRejected("malformed")
    return value


def encode_segment(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def sign_request_token(key: Ed25519PrivateKey, kid: str, claims: dict) -> str:
    header = {"alg": "EdDSA", "typ": "JWT", "kid": kid}
    signing_input = ".".join(encode_segment(json.dumps(part).encode()) for part in (header, claims))
    return f"{signing_input}.{encode_segment(key.sign(signing_input.encode()))}"


def public_jwk(key: Ed25519PrivateKey, kid: str) -> dict:
    return {
        "kty": "OKP",
        "crv": "Ed25519",
        "x": encode_segment(key.public_key().public_bytes_raw()),
        "kid": kid,
        "alg": "EdDSA",
        "use": "sig",
    }

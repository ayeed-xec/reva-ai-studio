from __future__ import annotations

import base64
import json
import re
import secrets
import socket
import threading
import time
import uuid
from collections.abc import Awaitable, Callable, Mapping
from dataclasses import dataclass
from datetime import UTC, datetime, timedelta
from typing import TYPE_CHECKING, cast

import uvicorn
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat
from starlette.applications import Starlette
from starlette.requests import Request
from starlette.responses import JSONResponse, Response
from starlette.routing import Route

from reva_studio.deliveries import sign_delivery
from reva_studio.extension import METHODS, problem, unix_now
from reva_studio.settings import Settings

if TYPE_CHECKING:
    from reva_studio.host_api import JsonValue, KvEntry, Schedule
    from reva_studio.tokens import Persona

API = "/api/extensions/v1"
KEY_PATTERN = re.compile(r"^[A-Za-z0-9._:-]{1,200}$")
MAX_VALUE_BYTES = 64 * 1024
STARTUP_SECONDS = 10.0
TOKEN_LIFETIME_SECONDS = 60

Json = dict[str, object]
HostExtension = Callable[[Request, "FakeHost"], Awaitable[Response | None]]
Answer = Callable[[Request, str], Awaitable[Response]]


@dataclass(frozen=True)
class FakeInstallation:
    """What the admin approved: the extension id, its host permissions and its callback names."""

    extension_id: str
    host_permissions: tuple[str, ...]
    callbacks: tuple[str, ...]


@dataclass(frozen=True)
class FakeCaller:
    """The person a fake request token names."""

    persona: Persona
    permissions: tuple[str, ...]
    user_id: str | None = None


@dataclass(frozen=True)
class SignedDelivery:
    """A delivery body and the headers that sign it."""

    headers: dict[str, str]
    body: bytes


def _stamp(moment: datetime) -> str:
    return moment.astimezone(UTC).strftime("%Y-%m-%dT%H:%M:%SZ")


def _segment(value: object) -> str:
    return base64.urlsafe_b64encode(json.dumps(value, separators=(",", ":")).encode()).rstrip(b"=").decode()


async def _body(request: Request) -> object:
    try:
        return json.loads(await request.body())
    except ValueError:
        return None


class FakeHost:
    """An in-memory REVA AI Studio host for tests and local runs: key set, host API, tokens and deliveries."""

    def __init__(self, installation: FakeInstallation) -> None:
        self.installation = installation
        self.installation_token = secrets.token_urlsafe(24)
        self.webhook_secret = secrets.token_hex(32)
        self.url = ""
        self._key = Ed25519PrivateKey.generate()
        self._kid = f"fake-{secrets.token_hex(4)}"
        self._entries: dict[str, KvEntry] = {}
        self._schedules: dict[str, Schedule] = {}
        self._server: uvicorn.Server | None = None
        self._thread: threading.Thread | None = None
        self._routes: list[tuple[str, re.Pattern[str], str | None, Answer]] = [
            ("GET", re.compile(f"^{API}/health$"), None, self._health),
            ("GET", re.compile(f"^{API}/installation$"), None, self._describe_installation),
            ("GET", re.compile(f"^{API}/kv$"), "kv.read", self._list_keys),
            ("GET", re.compile(f"^{API}/kv/([^/]+)$"), "kv.read", self._read_entry),
            ("PUT", re.compile(f"^{API}/kv/([^/]+)$"), "kv.write", self._write_entry),
            ("DELETE", re.compile(f"^{API}/kv/([^/]+)$"), "kv.write", self._delete_entry),
            ("GET", re.compile(f"^{API}/schedules$"), "schedules.manage", self._list_schedules),
            ("POST", re.compile(f"^{API}/schedules$"), "schedules.manage", self._create_schedule),
            ("DELETE", re.compile(f"^{API}/schedules/([^/]+)$"), "schedules.manage", self._delete_schedule),
            ("POST", re.compile(f"^{API}/events$"), "events.publish", self._publish),
        ]

    @classmethod
    def start(
        cls, installation: FakeInstallation, port: int = 0, extension: HostExtension | None = None
    ) -> FakeHost:
        """Start a fake host on 127.0.0.1 in a background thread."""
        host = cls(installation)

        async def endpoint(request: Request) -> Response:
            answer = None if extension is None else await extension(request, host)
            return answer if answer is not None else await host.answer(request)

        app = Starlette(routes=[Route("/{path:path}", endpoint, methods=METHODS)])
        listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        listener.bind(("127.0.0.1", port))
        host.url = f"http://127.0.0.1:{listener.getsockname()[1]}"
        server = uvicorn.Server(uvicorn.Config(app, log_level="warning", lifespan="off"))
        host._server = server
        host._thread = threading.Thread(target=server.run, kwargs={"sockets": [listener]}, daemon=True)
        host._thread.start()
        deadline = time.monotonic() + STARTUP_SECONDS
        while not server.started:
            if time.monotonic() > deadline:
                raise RuntimeError(
                    f"The fake host did not start on {host.url} within {STARTUP_SECONDS} seconds."
                )
            time.sleep(0.01)
        return host

    def close(self) -> None:
        """Stop the fake host."""
        if self._server is not None and self._thread is not None:
            self._server.should_exit = True
            self._thread.join()

    def settings_for(self, extension_url: str, port: int) -> Settings:
        """Settings that point an extension at this fake host."""
        return Settings(
            host_url=self.url,
            extension_url=extension_url,
            installation_token=self.installation_token,
            webhook_secrets=(self.webhook_secret,),
            port=port,
        )

    def request_token(self, caller: FakeCaller, now: int | None = None) -> str:
        """A request token for the caller, signed as the host signs it."""
        issued_at = unix_now() if now is None else now
        claims = {
            "iss": self.url,
            "aud": self.installation.extension_id,
            "sub": caller.user_id or str(uuid.uuid4()),
            "persona": caller.persona,
            "permissions": list(caller.permissions),
            "request_id": str(uuid.uuid4()),
            "iat": issued_at,
            "exp": issued_at + TOKEN_LIFETIME_SECONDS,
        }
        signing_input = f"{_segment({'alg': 'EdDSA', 'typ': 'JWT', 'kid': self._kid})}.{_segment(claims)}"
        signature = base64.urlsafe_b64encode(self._key.sign(signing_input.encode())).rstrip(b"=").decode()
        return f"{signing_input}.{signature}"

    def signed_delivery(
        self, event_type: str, data: Mapping[str, object], now: int | None = None
    ) -> SignedDelivery:
        """A fresh delivery of the event, signed with the webhook secret."""
        signed_at = unix_now() if now is None else now
        delivery_id = str(uuid.uuid4())
        occurred_at = _stamp(datetime.fromtimestamp(signed_at, UTC))
        body = json.dumps(
            {"id": delivery_id, "type": event_type, "occurred_at": occurred_at, "data": dict(data)}
        )
        encoded = body.encode()
        return SignedDelivery(sign_delivery([self.webhook_secret], delivery_id, signed_at, encoded), encoded)

    async def answer(self, request: Request) -> Response:
        """The host API's answer to a request."""
        path = request.url.path
        if request.method == "GET" and path == "/.well-known/jwks.json":
            raw = self._key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw)
            x = base64.urlsafe_b64encode(raw).rstrip(b"=").decode()
            jwk = {"kty": "OKP", "crv": "Ed25519", "kid": self._kid, "x": x, "alg": "EdDSA", "use": "sig"}
            return JSONResponse({"keys": [jwk]})
        for method, pattern, permission, handle in self._routes:
            match = pattern.match(path) if method == request.method else None
            if match is not None:
                return await self._authorized(
                    request, permission, handle, match.group(1) if match.groups() else ""
                )
        return problem(404, "not_found", f"The host API has no {request.method} {path}.")

    async def _authorized(
        self, request: Request, permission: str | None, handle: Answer, parameter: str
    ) -> Response:
        if request.headers.get("authorization") != f"Bearer {self.installation_token}":
            message = "Send the installation token from STUDIO_INSTALLATION_TOKEN as a bearer token."
            return problem(401, "invalid_installation_token", message)
        if permission is not None and permission not in self.installation.host_permissions:
            message = f"This call needs the {permission} host permission; request it in the manifest."
            return problem(403, "host_permission_required", message)
        return await handle(request, parameter)

    async def _health(self, _request: Request, _parameter: str) -> Response:
        return JSONResponse({"status": "ok", "protocol": "v1", "time": _stamp(datetime.now(UTC))})

    async def _describe_installation(self, _request: Request, _parameter: str) -> Response:
        return JSONResponse(
            {
                "id": "00000000-0000-4000-8000-000000000001",
                "extension_id": self.installation.extension_id,
                "version": "0.0.0",
                "host_permissions": list(self.installation.host_permissions),
                "installed_at": _stamp(datetime.now(UTC)),
            }
        )

    async def _list_keys(self, request: Request, _parameter: str) -> Response:
        prefix = request.query_params.get("prefix", "")
        after = request.query_params.get("after", "")
        limit = int(request.query_params.get("limit", "100"))
        keys = sorted(key for key in self._entries if key.startswith(prefix) and key > after)
        page = keys[:limit]
        if len(keys) > limit and page:
            return JSONResponse({"keys": page, "next_after": page[-1]})
        return JSONResponse({"keys": page})

    async def _read_entry(self, _request: Request, key: str) -> Response:
        entry = self._entries.get(key)
        return (
            problem(404, "not_found", f"No entry has the key {key}.")
            if entry is None
            else JSONResponse(entry)
        )

    async def _write_entry(self, request: Request, key: str) -> Response:
        write = await _body(request)
        if not KEY_PATTERN.match(key):
            return problem(
                422,
                "invalid_key",
                "Keys are 1 to 200 letters, digits, dots, underscores, colons and hyphens.",
            )
        if not isinstance(write, dict) or "value" not in write:
            return problem(400, "invalid_body", "Send a JSON object with a value.")
        if len(json.dumps(write["value"]).encode()) > MAX_VALUE_BYTES:
            return problem(413, "value_too_large", "Values are at most 64 KiB once encoded.")
        current = self._entries[key]["version"] if key in self._entries else 0
        expected = write.get("if_version")
        if isinstance(expected, int) and expected != current:
            message = f"The entry is at version {current}, not {expected}. Read it again and retry."
            return problem(409, "version_conflict", message)
        entry: KvEntry = {
            "key": key,
            "value": cast("JsonValue", write["value"]),
            "version": current + 1,
            "updated_at": _stamp(datetime.now(UTC)),
        }
        self._entries[key] = entry
        return JSONResponse(entry)

    async def _delete_entry(self, _request: Request, key: str) -> Response:
        self._entries.pop(key, None)
        return Response(status_code=204)

    async def _list_schedules(self, _request: Request, _parameter: str) -> Response:
        return JSONResponse({"schedules": list(self._schedules.values())})

    async def _create_schedule(self, request: Request, _parameter: str) -> Response:
        wanted = await _body(request)
        if not isinstance(wanted, dict) or not isinstance(wanted.get("callback"), str):
            return problem(400, "invalid_body", "Send a JSON object with a callback name.")
        callback = str(wanted["callback"])
        if callback not in self.installation.callbacks:
            return problem(422, "unknown_callback", f"The manifest declares no callback named {callback}.")
        cron, delay = wanted.get("cron"), wanted.get("delay_seconds")
        if isinstance(cron, str) == isinstance(delay, int):
            return problem(422, "invalid_schedule", "Give exactly one of cron and delay_seconds.")
        now = datetime.now(UTC)
        payload = wanted.get("payload")
        schedule: Schedule = {
            "id": str(uuid.uuid4()),
            "callback": callback,
            "next_run_at": _stamp(now + timedelta(seconds=delay if isinstance(delay, int) else 60)),
            "payload": cast("dict[str, JsonValue]", payload) if isinstance(payload, dict) else {},
            "created_at": _stamp(now),
        }
        if isinstance(cron, str):
            schedule["cron"] = cron
        self._schedules[schedule["id"]] = schedule
        return JSONResponse(schedule, status_code=201)

    async def _delete_schedule(self, _request: Request, schedule_id: str) -> Response:
        if self._schedules.pop(schedule_id, None) is None:
            return problem(404, "not_found", f"No schedule has the id {schedule_id}.")
        return Response(status_code=204)

    async def _publish(self, request: Request, _parameter: str) -> Response:
        event = await _body(request)
        if (
            not isinstance(event, dict)
            or not isinstance(event.get("type"), str)
            or not isinstance(event.get("data"), dict)
        ):
            return problem(400, "invalid_body", "Send a JSON object with a type and a data object.")
        owner = self.installation.extension_id
        if not str(event["type"]).startswith(f"{owner}."):
            return problem(422, "foreign_event_type", f"Event types start with {owner}. followed by a name.")
        return JSONResponse({"id": str(uuid.uuid4())}, status_code=202)

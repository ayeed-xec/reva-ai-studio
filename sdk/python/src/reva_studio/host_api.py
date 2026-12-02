from __future__ import annotations

from typing import Literal, NotRequired, TypeAlias, TypedDict, cast
from urllib.parse import quote

import httpx

JsonValue: TypeAlias = "bool | int | float | str | list[JsonValue] | dict[str, JsonValue] | None"


class HostApiError(Exception):
    """A host API answer other than success, with the host's error code and message."""

    def __init__(self, status: int, code: str, message: str) -> None:
        super().__init__(f"{status} {code}: {message}")
        self.status = status
        self.code = code
        self.message = message


class Problem(TypedDict):
    """The Problem object of the host API."""

    code: str
    message: str


class Jwk(TypedDict):
    """The Jwk object of the host API."""

    kty: Literal["OKP"]
    crv: Literal["Ed25519"]
    kid: str
    x: str
    alg: NotRequired[Literal["EdDSA"]]
    use: NotRequired[Literal["sig"]]


class JwkSet(TypedDict):
    """The JwkSet object of the host API."""

    keys: list[Jwk]


class Health(TypedDict):
    """The Health object of the host API."""

    status: Literal["ok"]
    protocol: Literal["v1"]
    time: str


class Installation(TypedDict):
    """The Installation object of the host API."""

    id: str
    extension_id: str
    version: str
    host_permissions: list[str]
    installed_at: str


class KvEntry(TypedDict):
    """The KvEntry object of the host API."""

    key: str
    value: JsonValue
    version: int
    updated_at: str


class KvWrite(TypedDict):
    """The KvWrite object of the host API."""

    value: JsonValue
    if_version: NotRequired[int]


class KvKeyPage(TypedDict):
    """The KvKeyPage object of the host API."""

    keys: list[str]
    next_after: NotRequired[str]


class ScheduleRequest(TypedDict):
    """Exactly one of cron and delay_seconds."""

    callback: str
    cron: NotRequired[str]
    delay_seconds: NotRequired[int]
    payload: NotRequired[dict[str, JsonValue]]


class Schedule(TypedDict):
    """The Schedule object of the host API."""

    id: str
    callback: str
    cron: NotRequired[str]
    next_run_at: str
    payload: dict[str, JsonValue]
    created_at: str


class ScheduleList(TypedDict):
    """The ScheduleList object of the host API."""

    schedules: list[Schedule]


class EventPublication(TypedDict):
    """The EventPublication object of the host API."""

    type: str
    data: dict[str, JsonValue]


class PublishedEvent(TypedDict):
    """The PublishedEvent object of the host API."""

    id: str


class HostClient:
    """Calls the host API with the installation token."""

    def __init__(
        self,
        host_url: str,
        installation_token: str,
        timeout: float = 10.0,
        transport: httpx.AsyncBaseTransport | None = None,
    ) -> None:
        self._client = httpx.AsyncClient(
            base_url=host_url,
            headers={"authorization": f"Bearer {installation_token}"},
            timeout=timeout,
            transport=transport,
        )

    async def aclose(self) -> None:
        """Close the connections the client holds."""
        await self._client.aclose()

    async def _send(
        self,
        method: str,
        path: str,
        params: dict[str, str | int | None] | None = None,
        body: object = None,
    ) -> httpx.Response:
        query = {name: value for name, value in (params or {}).items() if value is not None}
        response = await self._client.request(method, path, params=query, json=body)
        if response.is_success:
            return response
        try:
            problem = cast("dict[str, object]", response.json())
        except ValueError:
            problem = {}
        raise HostApiError(
            response.status_code,
            str(problem.get("code", "unexpected_answer")),
            str(problem.get("message", f"The host answered {response.status_code} to {method} {path}.")),
        )

    async def get_jwks(self) -> JwkSet:
        """The public keys that sign request tokens."""
        response = await self._send("GET", "/.well-known/jwks.json")
        return cast("JwkSet", response.json())

    async def get_health(self) -> Health:
        """Whether the host is up and accepts this installation token, and the host's clock."""
        response = await self._send("GET", "/api/extensions/v1/health")
        return cast("Health", response.json())

    async def get_installation(self) -> Installation:
        """The installation this token belongs to and the host permissions it holds."""
        response = await self._send("GET", "/api/extensions/v1/installation")
        return cast("Installation", response.json())

    async def list_kv_keys(
        self, *, prefix: str | None = None, after: str | None = None, limit: int | None = None
    ) -> KvKeyPage:
        """Keys in the installation's store, in ascending order. Needs kv.read."""
        response = await self._send(
            "GET", "/api/extensions/v1/kv", params={"prefix": prefix, "after": after, "limit": limit}
        )
        return cast("KvKeyPage", response.json())

    async def get_kv_entry(self, key: str) -> KvEntry:
        """One entry. Needs kv.read."""
        response = await self._send("GET", f"/api/extensions/v1/kv/{quote(key, safe='')}")
        return cast("KvEntry", response.json())

    async def put_kv_entry(self, key: str, body: KvWrite) -> KvEntry:
        """Create or replace an entry. Needs kv.write. With if_version, succeeds only if the entry is at that version, 0 meaning absent."""
        response = await self._send("PUT", f"/api/extensions/v1/kv/{quote(key, safe='')}", body=body)
        return cast("KvEntry", response.json())

    async def delete_kv_entry(self, key: str) -> None:
        """Delete an entry; deleting an absent entry succeeds. Needs kv.write."""
        await self._send("DELETE", f"/api/extensions/v1/kv/{quote(key, safe='')}")

    async def list_schedules(self) -> ScheduleList:
        """The installation's schedules. Needs schedules.manage."""
        response = await self._send("GET", "/api/extensions/v1/schedules")
        return cast("ScheduleList", response.json())

    async def create_schedule(self, body: ScheduleRequest) -> Schedule:
        """Ask for a callback on a cron expression or once after a delay. Needs schedules.manage."""
        response = await self._send("POST", "/api/extensions/v1/schedules", body=body)
        return cast("Schedule", response.json())

    async def delete_schedule(self, schedule_id: str) -> None:
        """Stop a schedule. Needs schedules.manage."""
        await self._send("DELETE", f"/api/extensions/v1/schedules/{quote(schedule_id, safe='')}")

    async def publish_event(self, body: EventPublication) -> PublishedEvent:
        """Publish an event under the extension's id to its subscribers. Needs events.publish."""
        response = await self._send("POST", "/api/extensions/v1/events", body=body)
        return cast("PublishedEvent", response.json())

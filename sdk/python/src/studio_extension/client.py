import json
import urllib.error
import urllib.parse
import urllib.request
from typing import Any, Literal, TypedDict

API = "/api/extensions/v1"


class Entry(TypedDict):
    key: str
    value: Any
    updated_at: str


class User(TypedDict):
    id: str
    display_name: str
    email: str
    persona: Literal["student", "faculty", "researcher", "admin"]


class Health(TypedDict):
    status: Literal["ok"]
    protocol: Literal["v1"]
    installation_id: str


class HostError(Exception):
    def __init__(self, status: int, code: str, message: str):
        super().__init__(f"The host answered {status} {code}: {message}")
        self.status = status
        self.code = code
        self.message = message


class HostClient:
    def __init__(self, host_url: str, installation_token: str, timeout: float = 10.0):
        self.host_url = host_url.rstrip("/")
        self._token = installation_token
        self._timeout = timeout

    def get_value(self, key: str) -> Entry | None:
        try:
            return self._call("GET", f"{API}/kv/{quote(key)}")
        except HostError as error:
            if error.status == 404:
                return None
            raise

    def put_value(self, key: str, value: Any) -> Entry:
        return self._call("PUT", f"{API}/kv/{quote(key)}", {"value": value})

    def delete_value(self, key: str) -> None:
        self._call("DELETE", f"{API}/kv/{quote(key)}")

    def publish_event(self, event_type: str, data: dict) -> str:
        return self._call("POST", f"{API}/events", {"type": event_type, "data": data})["id"]

    def get_user(self, user_id: str) -> User:
        return self._call("GET", f"{API}/users/{quote(user_id)}")

    def get_health(self) -> Health:
        return self._call("GET", f"{API}/health")

    def get_signing_keys(self) -> dict:
        return self._call("GET", "/.well-known/jwks.json")

    def _call(self, method: str, path: str, body: Any = None) -> Any:
        request = urllib.request.Request(
            self.host_url + path,
            method=method,
            data=None if body is None else json.dumps(body).encode(),
            headers={"Authorization": f"Bearer {self._token}", "Content-Type": "application/json"},
        )
        try:
            with urllib.request.urlopen(request, timeout=self._timeout) as response:
                payload = response.read()
        except urllib.error.HTTPError as error:
            with error:
                raise host_error(error.code, error.read()) from None
        return json.loads(payload) if payload else None


def quote(segment: str) -> str:
    return urllib.parse.quote(segment, safe="")


def host_error(status: int, payload: bytes) -> HostError:
    try:
        problem = json.loads(payload)
        return HostError(status, problem["code"], problem["message"])
    except (ValueError, KeyError, TypeError):
        return HostError(status, "unexpected_answer", payload.decode(errors="replace")[:200])

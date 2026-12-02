import argparse
import http.client
import json
import os
import re
import secrets
import subprocess
import sys
import threading
import time
import urllib.parse
import uuid
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

from .extension import Response, json_response, path_pattern, problem
from .token import public_jwk, sign_request_token
from .webhook import SIGNATURE_HEADER, TIMESTAMP_HEADER, webhook_signature

KID = "fake-host"
API = "/api/extensions/v1"
VALUE_LIMIT = 64 * 1024
KEY = re.compile(r"^[A-Za-z0-9._:-]{1,200}$")
EVENT_TYPE = re.compile(r"^[a-z][a-z0-9]*\.[a-z][a-z0-9_]*$")
PERSONAS = ("student", "faculty", "researcher", "admin")


def now_rfc3339() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


class FakeHost:
    def __init__(self, manifest: dict, port: int = 8790, persona: str = "student"):
        self.manifest = manifest
        self.base_url = manifest["base_url"]
        self.installation_id = str(uuid.uuid4())
        self.installation_token = secrets.token_urlsafe(32)
        self.webhook_secret = secrets.token_urlsafe(32)
        self.user = {"id": str(uuid.uuid4()), "display_name": "Asha Rao", "email": "asha.rao@example.edu", "persona": persona}
        self.store: dict[str, dict] = {}
        self.published: list[dict] = []
        self._approved = frozenset(manifest["permissions"])
        self._key = Ed25519PrivateKey.generate()
        self._server = ThreadingHTTPServer(("127.0.0.1", port), handler_for(self))
        self._thread = threading.Thread(target=self._server.serve_forever, daemon=True)

    @property
    def url(self) -> str:
        return f"http://127.0.0.1:{self._server.server_address[1]}"

    def environment(self) -> dict[str, str]:
        return {
            "STUDIO_HOST_URL": self.url,
            "STUDIO_INSTALLATION_TOKEN": self.installation_token,
            "STUDIO_WEBHOOK_SECRET": self.webhook_secret,
        }

    def start(self) -> "FakeHost":
        self._thread.start()
        return self

    def stop(self) -> None:
        self._server.shutdown()
        self._server.server_close()

    def __enter__(self) -> "FakeHost":
        return self.start()

    def __exit__(self, *exc) -> None:
        self.stop()

    def request_token(self, now: int | None = None) -> str:
        issued = int(time.time()) if now is None else now
        claims = {
            "iss": self.url,
            "aud": self.manifest["id"],
            "sub": self.user["id"],
            "installation_id": self.installation_id,
            "persona": self.user["persona"],
            "permissions": sorted(self._approved),
            "jti": str(uuid.uuid4()),
            "iat": issued,
            "exp": issued + 60,
        }
        return sign_request_token(self._key, KID, claims)

    def deliver(self, event_type: str, data: dict) -> int:
        paths = [e["path"] for e in self.manifest.get("events", []) if e["event"] == event_type]
        if not paths:
            raise ValueError(f"{self.manifest['id']} does not subscribe to {event_type}.")
        return self._post_signed(paths[0], event_type, data)

    def trigger(self, schedule_name: str) -> int:
        paths = [s["path"] for s in self.manifest.get("schedules", []) if s["name"] == schedule_name]
        if not paths:
            raise ValueError(f"{self.manifest['id']} has no schedule named {schedule_name}.")
        return self._post_signed(paths[0], f"schedule.{schedule_name}", {"scheduled_for": now_rfc3339()})

    def _post_signed(self, path: str, event_type: str, data: dict) -> int:
        envelope = {
            "id": str(uuid.uuid4()),
            "type": event_type,
            "occurred_at": now_rfc3339(),
            "installation_id": self.installation_id,
            "data": data,
        }
        body = json.dumps(envelope).encode()
        timestamp = int(time.time())
        headers = {
            "Content-Type": "application/json",
            TIMESTAMP_HEADER: str(timestamp),
            SIGNATURE_HEADER: webhook_signature(self.webhook_secret, timestamp, body),
        }
        return self._send("POST", path, b"", body, headers).status

    def _send(self, method: str, path: str, query: bytes, body: bytes, headers: dict[str, str]) -> Response:
        target = urllib.parse.urlsplit(self.base_url)
        connection = http.client.HTTPConnection(target.hostname, target.port, timeout=30)
        try:
            connection.request(method, target.path + path + (f"?{query.decode()}" if query else ""), body, headers)
            answer = connection.getresponse()
            return Response(answer.status, answer.read(), answer.getheader("Content-Type", "application/octet-stream"))
        except OSError:
            return problem(503, "extension_unavailable", "This extension is not responding. Start it, then try again.")
        finally:
            connection.close()

    def handle(self, method: str, target: str, headers, body: bytes) -> Response:
        parts = urllib.parse.urlsplit(target)
        path = parts.path
        if method == "GET" and path == "/.well-known/jwks.json":
            return json_response(200, {"keys": [public_jwk(self._key, KID)]})
        if path.startswith(API + "/"):
            if headers.get("Authorization") != f"Bearer {self.installation_token}":
                return problem(401, "invalid_installation_token", "Send the installation token the fake host printed.")
            return self._api(method, path.removeprefix(API), body)
        prefix = f"/api/ext/{self.manifest['id']}"
        if path.startswith(prefix + "/"):
            return self._proxy(method, path.removeprefix(prefix), parts.query.encode(), headers, body)
        if method == "POST" and path.startswith("/fake/events/"):
            return self._fake_delivery(self.deliver, path.removeprefix("/fake/events/"), body)
        if method == "POST" and path.startswith("/fake/schedules/"):
            return self._fake_delivery(lambda name, _: self.trigger(name), path.removeprefix("/fake/schedules/"), body)
        if method == "GET" and path == "/fake/events":
            return json_response(200, self.published)
        return problem(404, "not_found", f"The fake host has no {method} {path}.")

    def _fake_delivery(self, send, name: str, body: bytes) -> Response:
        try:
            status = send(name, json.loads(body) if body else {})
        except ValueError as error:
            return problem(404, "not_subscribed", str(error))
        return json_response(200, {"extension_status": status})

    def _proxy(self, method: str, rest: str, query: bytes, headers, body: bytes) -> Response:
        declared = [*self.manifest.get("routes", []), *({"method": "GET", **p} for p in self.manifest.get("pages", []))]
        matches = [r for r in declared if r["method"] == method and path_pattern(r["path"]).match(rest)]
        if not matches:
            return problem(404, "not_found", f"{self.manifest['id']} declares no {method} {rest}.")
        if matches[0]["permission"] not in self._approved:
            return problem(403, "permission_required", f"This needs the {matches[0]['permission']} permission.")
        forwarded = {"Authorization": f"Bearer {self.request_token()}"}
        if headers.get("Content-Type"):
            forwarded["Content-Type"] = headers["Content-Type"]
        return self._send(method, rest, query, body, forwarded)

    def _api(self, method: str, path: str, body: bytes) -> Response:
        if path.startswith("/kv/"):
            return self._kv(method, urllib.parse.unquote(path.removeprefix("/kv/")), body)
        if method == "POST" and path == "/events":
            return self._publish(body)
        if method == "GET" and path.startswith("/users/"):
            if "people.list_users" not in self._approved:
                return problem(403, "permission_not_approved", "Request people.list_users in plugin.json to look up people.")
            if path.removeprefix("/users/") != self.user["id"]:
                return problem(404, "user_not_found", "No person has that id.")
            return json_response(200, self.user)
        if method == "GET" and path == "/health":
            return json_response(200, {"status": "ok", "protocol": "v1", "installation_id": self.installation_id})
        return problem(404, "not_found", f"The host API has no {method} {path}.")

    def _kv(self, method: str, key: str, body: bytes) -> Response:
        if not KEY.match(key):
            return problem(400, "invalid_key", "Keys are 1 to 200 letters, digits, dots, underscores, colons or hyphens.")
        if method == "GET":
            entry = self.store.get(key)
            return json_response(200, entry) if entry else problem(404, "key_not_found", f"Nothing is stored under {key}.")
        if method == "DELETE":
            self.store.pop(key, None)
            return Response(204, b"")
        if method == "PUT":
            request = json.loads(body or b"null")
            if not isinstance(request, dict) or "value" not in request:
                return problem(400, "invalid_body", "Send {\"value\": ...}.")
            if len(json.dumps(request["value"]).encode()) > VALUE_LIMIT:
                return problem(413, "value_too_large", "Values are limited to 64 KiB.")
            self.store[key] = {"key": key, "value": request["value"], "updated_at": now_rfc3339()}
            return json_response(200, self.store[key])
        return problem(404, "not_found", f"The key-value store has no {method}.")

    def _publish(self, body: bytes) -> Response:
        request = json.loads(body or b"null")
        if not isinstance(request, dict) or not isinstance(request.get("data"), dict) or not EVENT_TYPE.match(str(request.get("type"))):
            return problem(400, "invalid_event", "Send {\"type\": \"<id>.<name>\", \"data\": {...}}.")
        if not request["type"].startswith(self.manifest["id"] + "."):
            return problem(403, "event_outside_namespace", f"Event types must start with {self.manifest['id']}.")
        event = {"id": str(uuid.uuid4()), "type": request["type"], "data": request["data"]}
        self.published.append(event)
        print(f"Published {event['type']}: {json.dumps(event['data'])}", flush=True)
        return json_response(202, {"id": event["id"]})


def handler_for(host: FakeHost):
    class FakeHostHandler(BaseHTTPRequestHandler):
        def answer(self):
            body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
            response = host.handle(self.command, self.path, self.headers, body)
            self.send_response(response.status)
            self.send_header("Content-Type", response.content_type)
            self.send_header("Content-Length", str(len(response.body)))
            self.end_headers()
            self.wfile.write(response.body)

        do_GET = do_POST = do_PUT = do_PATCH = do_DELETE = answer

    return FakeHostHandler


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="python -m studio_extension.fake_host",
        description="Run a fake REVA AI Studio host for one extension, and optionally start the extension.",
    )
    parser.add_argument("manifest", help="path to the extension's plugin.json")
    parser.add_argument("--port", type=int, default=8790)
    parser.add_argument("--persona", choices=PERSONAS, default="student")
    parser.add_argument("command", nargs=argparse.REMAINDER, help="after --, the command that starts the extension")
    args = parser.parse_args(argv)
    manifest = json.loads(Path(args.manifest).read_text())
    command = args.command[1:] if args.command[:1] == ["--"] else args.command
    with FakeHost(manifest, args.port, args.persona) as host:
        print(f"Fake host on {host.url} for {manifest['id']} at {host.base_url}")
        for route in manifest.get("routes", []):
            print(f"  {route['method']} {host.url}/api/ext/{manifest['id']}{route['path']}")
        for page in manifest.get("pages", []):
            print(f"  page {host.url}/api/ext/{manifest['id']}{page['path']}")
        for event in manifest.get("events", []):
            print(f"  send {event['event']}: curl -X POST -d '{{}}' {host.url}/fake/events/{event['event']}")
        if not command:
            for name, value in host.environment().items():
                print(f"export {name}={value}")
            print("Start the extension with these variables. Press Ctrl-C to stop.", flush=True)
            threading.Event().wait()
        sys.stdout.flush()
        return subprocess.run(command, env={**os.environ, **host.environment()}).returncode


if __name__ == "__main__":
    try:
        sys.exit(main())
    except KeyboardInterrupt:
        sys.exit(130)

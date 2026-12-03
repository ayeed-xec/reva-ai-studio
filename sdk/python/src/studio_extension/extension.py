import json
import os
import re
import threading
import time
import urllib.parse
from dataclasses import dataclass, field
from pathlib import Path
from socketserver import ThreadingMixIn
from wsgiref.simple_server import WSGIServer, make_server

from .client import HostClient, HostError
from .token import RequestContext, SeenTokens, TokenRejected, TokenVerifier
from .webhook import WebhookReceiver, WebhookRejected

KEY_REFRESH_SECONDS = 60
STATUS_TEXT = {200: "OK", 400: "Bad Request", 401: "Unauthorized", 403: "Forbidden", 404: "Not Found", 500: "Internal Server Error"}


@dataclass(frozen=True)
class Request:
    method: str
    path: str
    params: dict[str, str]
    query: dict[str, list[str]]
    body: bytes
    context: RequestContext

    def json(self):
        return json.loads(self.body) if self.body else None


@dataclass(frozen=True)
class Response:
    status: int
    body: bytes
    content_type: str = "application/json"
    headers: dict[str, str] = field(default_factory=dict)


def json_response(status: int, value) -> Response:
    return Response(status, json.dumps(value).encode())


def problem(status: int, code: str, message: str) -> Response:
    return json_response(status, {"code": code, "message": message})


def path_pattern(template: str) -> re.Pattern:
    parts = re.split(r"\{([a-z_][a-z0-9_]*)\}", template)
    literal = [re.escape(part) if index % 2 == 0 else f"(?P<{part}>[^/]+)" for index, part in enumerate(parts)]
    return re.compile("^" + "".join(literal) + "$")


class ThreadingWSGIServer(ThreadingMixIn, WSGIServer):
    daemon_threads = True


class Extension:
    def __init__(self, manifest: dict, host: HostClient, webhook_secret: str):
        self.manifest = manifest
        self.host = host
        self._receiver = WebhookReceiver(webhook_secret)
        self._seen = SeenTokens()
        self._routes: list[tuple[str, re.Pattern, str, object]] = []
        self._deliveries: dict[str, dict[str, object]] = {}
        self._verifier: TokenVerifier | None = None
        self._keys_fetched_at = 0.0
        self._keys_lock = threading.Lock()

    @classmethod
    def from_environment(cls, manifest_path) -> "Extension":
        manifest = json.loads(Path(manifest_path).read_text())
        missing = [name for name in ("STUDIO_HOST_URL", "STUDIO_INSTALLATION_TOKEN", "STUDIO_WEBHOOK_SECRET") if not os.environ.get(name)]
        if missing:
            raise RuntimeError(
                f"Set {', '.join(missing)} before starting {manifest['id']}. "
                "The fake host prints them, and the admin console shows them when an installation is approved."
            )
        host = HostClient(os.environ["STUDIO_HOST_URL"], os.environ["STUDIO_INSTALLATION_TOKEN"])
        return cls(manifest, host, os.environ["STUDIO_WEBHOOK_SECRET"])

    def route(self, method: str, path: str):
        declared = [r for r in self.manifest.get("routes", []) if r["method"] == method and r["path"] == path]
        if not declared:
            raise ValueError(f"{method} {path} is not a route in the manifest; add it to routes in plugin.json first.")
        return self._register(method, path, declared[0]["permission"])

    def page(self, path: str):
        declared = [p for p in self.manifest.get("pages", []) if p["path"] == path]
        if not declared:
            raise ValueError(f"{path} is not a page in the manifest; add it to pages in plugin.json first.")
        return self._register("GET", path, declared[0]["permission"])

    def event(self, name: str):
        paths = [e["path"] for e in self.manifest.get("events", []) if e["event"] == name]
        if not paths:
            raise ValueError(f"{name} is not subscribed in the manifest; add it to events in plugin.json first.")
        return self._register_delivery(paths[0], name)

    def schedule(self, name: str):
        paths = [s["path"] for s in self.manifest.get("schedules", []) if s["name"] == name]
        if not paths:
            raise ValueError(f"{name} is not a schedule in the manifest; add it to schedules in plugin.json first.")
        return self._register_delivery(paths[0], f"schedule.{name}")

    def serve(self, port: int | None = None) -> None:
        bound = port if port is not None else urllib.parse.urlsplit(self.manifest["base_url"]).port or 80
        with make_server("127.0.0.1", bound, self, server_class=ThreadingWSGIServer) as server:
            print(f"{self.manifest['name']} is listening on http://127.0.0.1:{bound}", flush=True)
            server.serve_forever()

    def __call__(self, environ, start_response):
        response = self.respond(
            environ["REQUEST_METHOD"],
            environ.get("PATH_INFO", "/"),
            environ.get("QUERY_STRING", ""),
            {key[5:].replace("_", "-"): value for key, value in environ.items() if key.startswith("HTTP_")},
            environ["wsgi.input"].read(int(environ.get("CONTENT_LENGTH") or 0)),
        )
        headers = [("Content-Type", response.content_type), *response.headers.items()]
        start_response(f"{response.status} {STATUS_TEXT.get(response.status, 'Status')}", headers)
        return [response.body]

    def respond(self, method: str, path: str, query: str, headers: dict[str, str], body: bytes) -> Response:
        if method == "GET" and path == "/healthz":
            return json_response(200, {"status": "ok"})
        if method == "GET" and path == "/plugin.json":
            return json_response(200, self.manifest)
        if method == "POST" and path in self._deliveries:
            return self._receive(path, headers, body)
        for route_method, pattern, permission, handler in self._routes:
            matched = pattern.match(path)
            if matched and route_method == method:
                return self._dispatch(handler, permission, method, path, matched.groupdict(), query, headers, body)
        return problem(404, "not_found", f"{self.manifest['id']} has no {method} {path}.")

    def _register(self, method: str, path: str, permission: str):
        def register(handler):
            self._routes.append((method, path_pattern(path), permission, handler))
            return handler

        return register

    def _register_delivery(self, path: str, delivery_type: str):
        def register(handler):
            self._deliveries.setdefault(path, {})[delivery_type] = handler
            return handler

        return register

    def _dispatch(self, handler, permission, method, path, params, query, headers, body) -> Response:
        authorization = {k.lower(): v for k, v in headers.items()}.get("authorization", "")
        try:
            context = self._verify(authorization.removeprefix("Bearer ").strip())
            self._seen.claim(context, int(time.time()))
        except TokenRejected as rejected:
            return problem(401, "invalid_request_token", f"The request token was refused ({rejected.code}). Send the request through the host.")
        if not context.holds(permission):
            return problem(403, "permission_required", f"This needs the {permission} permission.")
        request = Request(method, path, params, urllib.parse.parse_qs(query), body, context)
        return as_response(handler(request))

    def _receive(self, path: str, headers: dict[str, str], body: bytes) -> Response:
        try:
            delivery = self._receiver.verify(headers, body, int(time.time()))
        except WebhookRejected as rejected:
            if rejected.code == "replayed":
                return json_response(200, {"received": "already handled"})
            status = 400 if rejected.code == "malformed_body" else 401
            code = "malformed_body" if status == 400 else "invalid_webhook_signature"
            return problem(status, code, f"The delivery was refused ({rejected.code}).")
        handler = self._deliveries[path].get(delivery.type)
        if handler is None:
            self._receiver.release(delivery)
            return problem(404, "not_subscribed", f"{path} does not handle {delivery.type}.")
        try:
            handler(delivery)
        except BaseException:
            self._receiver.release(delivery)
            raise
        self._receiver.mark_handled(delivery)
        return json_response(200, {"received": delivery.id})

    def _verify(self, token: str) -> RequestContext:
        now = int(time.time())
        try:
            return self._current_verifier(refresh=False).verify(token, now)
        except TokenRejected as rejected:
            if rejected.code != "unknown_key" or time.monotonic() - self._keys_fetched_at < KEY_REFRESH_SECONDS:
                raise
        return self._current_verifier(refresh=True).verify(token, now)

    def _current_verifier(self, refresh: bool) -> TokenVerifier:
        with self._keys_lock:
            if self._verifier is None or refresh:
                try:
                    jwks = self.host.get_signing_keys()
                except (HostError, OSError):
                    raise TokenRejected("unknown_key") from None
                self._verifier = TokenVerifier.from_jwks(
                    self.host.host_url, self.manifest["id"], self.manifest["permissions"], jwks
                )
                self._keys_fetched_at = time.monotonic()
            return self._verifier


def as_response(result) -> Response:
    if isinstance(result, Response):
        return result
    if isinstance(result, str):
        return Response(200, result.encode(), "text/html; charset=utf-8")
    return json_response(200, result)


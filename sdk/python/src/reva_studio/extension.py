from __future__ import annotations

import logging
import re
import time
from collections.abc import AsyncIterator, Awaitable, Callable, Mapping
from contextlib import asynccontextmanager
from dataclasses import dataclass
from typing import TYPE_CHECKING, Literal
from urllib.parse import unquote

from starlette.applications import Starlette
from starlette.responses import JSONResponse, Response
from starlette.routing import Route

from reva_studio.deliveries import Delivery, DeliveryError, DeliveryVerifier
from reva_studio.host_api import HostClient
from reva_studio.tokens import Caller, Persona, RemoteKeySet, RequestTokenError, RequestTokenVerifier

if TYPE_CHECKING:
    from pathlib import Path

    from starlette.requests import Request

    from reva_studio.settings import Settings

Method = Literal["GET", "POST", "PUT", "PATCH", "DELETE"]
METHODS: list[str] = ["GET", "POST", "PUT", "PATCH", "DELETE"]
PARAMETER = re.compile(r"^\{([a-z][a-z0-9_]*)\}$")
LOG = logging.getLogger("reva_studio")


@dataclass(frozen=True)
class Permission:
    """A permission the extension defines, and the personas it suggests should hold it."""

    name: str
    description: str
    personas: tuple[Persona, ...]


@dataclass(frozen=True)
class Page:
    """A page the shell shows at /ext/<id>/<path>, drawn by a custom element."""

    path: str
    label: str
    element: str
    permission: str


@dataclass(frozen=True)
class RouteContext:
    """What a route handler is given: the verified caller, path parameters, request and host client."""

    caller: Caller
    params: Mapping[str, str]
    request: Request
    host: HostClient


@dataclass(frozen=True)
class DeliveryContext:
    """What an event or callback handler is given: the verified delivery and the host client."""

    delivery: Delivery
    host: HostClient


RouteHandler = Callable[[RouteContext], Awaitable[Response]]
DeliveryHandler = Callable[[DeliveryContext], Awaitable[None]]


@dataclass(frozen=True)
class _Route:
    method: Method
    path: str
    permission: str
    pattern: re.Pattern[str]
    names: tuple[str, ...]
    handle: RouteHandler


@dataclass(frozen=True)
class _Callback:
    name: str
    path: str
    handle: DeliveryHandler


@dataclass(frozen=True)
class _Runtime:
    tokens: RequestTokenVerifier
    deliveries: DeliveryVerifier
    host: HostClient
    manifest: dict[str, object]
    module_source: bytes | None
    now: Callable[[], int]


def problem(status: int, code: str, message: str) -> JSONResponse:
    """An error answer in the host's shape: a stable code and a message for the person."""
    return JSONResponse({"code": code, "message": message}, status_code=status)


def unix_now() -> int:
    """The current time in whole seconds since the Unix epoch."""
    return int(time.time())


def _compile(path: str) -> tuple[re.Pattern[str], tuple[str, ...]]:
    names: list[str] = []
    parts = []
    for segment in path.split("/"):
        match = PARAMETER.match(segment)
        if match is None:
            parts.append(re.escape(segment))
        else:
            names.append(match.group(1))
            parts.append("([^/]+)")
    return re.compile(f"^{'/'.join(parts)}$"), tuple(names)


def _bearer(request: Request) -> str:
    authorization = request.headers.get("authorization", "")
    return authorization.removeprefix("Bearer ") if authorization.startswith("Bearer ") else ""


class Extension:
    """An extension's routes, pages and subscriptions, served as an ASGI app that follows protocol v1."""

    def __init__(
        self,
        extension_id: str,
        name: str,
        version: str,
        *,
        permissions: tuple[Permission, ...],
        host_permissions: tuple[str, ...] = (),
        description: str | None = None,
        webhook_path: str = "/webhooks/studio",
    ) -> None:
        self.id = extension_id
        self.name = name
        self.version = version
        self.permissions = permissions
        self.host_permissions = host_permissions
        self.description = description
        self.webhook_path = webhook_path
        self._routes: list[_Route] = []
        self._pages: list[Page] = []
        self._subscriptions: dict[str, DeliveryHandler] = {}
        self._callbacks: list[_Callback] = []
        self._module: tuple[str, Path] | None = None

    @property
    def pages(self) -> tuple[Page, ...]:
        """The pages registered so far."""
        return tuple(self._pages)

    @property
    def module_path(self) -> str | None:
        """The path the page module is served at, if the extension has one."""
        return None if self._module is None else self._module[0]

    @property
    def subscriptions(self) -> tuple[str, ...]:
        """The event types the extension subscribes to."""
        return tuple(self._subscriptions)

    @property
    def callback_paths(self) -> dict[str, str]:
        """Each callback's name and the path the host calls when it fires."""
        return {callback.name: callback.path for callback in self._callbacks}

    def route(self, method: Method, path: str, *, permission: str) -> Callable[[RouteHandler], RouteHandler]:
        """Register a handler for a route the host forwards to callers who hold the permission."""
        self._require_defined(permission, f"{method} {path}")

        def register(handle: RouteHandler) -> RouteHandler:
            pattern, names = _compile(path)
            self._routes.append(_Route(method, path, permission, pattern, names, handle))
            return handle

        return register

    def page(self, page: Page) -> None:
        """Add a page drawn by a custom element from the UI module."""
        self._require_defined(page.permission, f"page {page.path}")
        self._pages.append(page)

    def module(self, path: str, source: Path) -> None:
        """Serve the page module from a file at the given path."""
        self._module = (path, source)

    def on(self, event_type: str) -> Callable[[DeliveryHandler], DeliveryHandler]:
        """Subscribe a handler to an event type."""

        def register(handle: DeliveryHandler) -> DeliveryHandler:
            self._subscriptions[event_type] = handle
            return handle

        return register

    def callback(self, name: str, path: str) -> Callable[[DeliveryHandler], DeliveryHandler]:
        """Register a handler the host calls when a schedule for this callback fires."""

        def register(handle: DeliveryHandler) -> DeliveryHandler:
            self._callbacks.append(_Callback(name, path, handle))
            return handle

        return register

    def manifest(self, base_url: str) -> dict[str, object]:
        """The plugin.json this extension serves."""
        manifest: dict[str, object] = {
            "protocol": "v1",
            "id": self.id,
            "name": self.name,
            "version": self.version,
            "base_url": base_url,
            "permissions": [
                {"name": p.name, "description": p.description, "personas": list(p.personas)}
                for p in self.permissions
            ],
            "host_permissions": list(self.host_permissions),
            "routes": [
                {"method": r.method, "path": r.path, "permission": r.permission} for r in self._routes
            ],
            "callbacks": [{"name": c.name, "path": c.path} for c in self._callbacks],
        }
        if self.description is not None:
            manifest["description"] = self.description
        if self._pages and self._module is not None:
            manifest["pages"] = [
                {"path": p.path, "label": p.label, "element": p.element, "permission": p.permission}
                for p in self._pages
            ]
            manifest["ui"] = {"module": self._module[0]}
        if self._subscriptions:
            manifest["webhook"] = {"path": self.webhook_path, "events": list(self._subscriptions)}
        return manifest

    def asgi(self, settings: Settings, now: Callable[[], int] = unix_now) -> Starlette:
        """The ASGI app that serves this extension with the given settings."""
        runtime = _Runtime(
            tokens=RequestTokenVerifier(
                settings.host_url, self.id, RemoteKeySet(f"{settings.host_url}/.well-known/jwks.json")
            ),
            deliveries=DeliveryVerifier(settings.webhook_secrets),
            host=HostClient(settings.host_url, settings.installation_token),
            manifest=self.manifest(settings.extension_url),
            module_source=None if self._module is None else self._module[1].read_bytes(),
            now=now,
        )

        async def endpoint(request: Request) -> Response:
            try:
                return await self._dispatch(runtime, request)
            except RequestTokenError as error:
                return problem(401, "invalid_request_token", str(error))
            except DeliveryError as error:
                return problem(401, "invalid_delivery", str(error))
            except Exception:
                LOG.exception("%s failed while answering %s %s", self.id, request.method, request.url.path)
                message = (
                    f"{self.name} could not answer. Try again; if it keeps failing, "
                    "tell the extension's maintainer."
                )
                return problem(500, "extension_failed", message)

        @asynccontextmanager
        async def lifespan(_: Starlette) -> AsyncIterator[None]:
            yield
            await runtime.host.aclose()

        return Starlette(routes=[Route("/{path:path}", endpoint, methods=METHODS)], lifespan=lifespan)

    def _require_defined(self, permission: str, what: str) -> None:
        if all(defined.name != permission for defined in self.permissions):
            message = f"{what} needs {permission}, which {self.id} does not define; add it to permissions."
            raise ValueError(message)

    async def _dispatch(self, runtime: _Runtime, request: Request) -> Response:
        path, method = request.url.path, request.method
        if method == "GET" and path == "/plugin.json":
            return JSONResponse(runtime.manifest)
        if method == "GET" and path == "/healthz":
            return JSONResponse({"status": "ok"})
        if method == "GET" and self._module is not None and path == self._module[0] and runtime.module_source:
            await runtime.tokens.verify(_bearer(request), runtime.now())
            return Response(runtime.module_source, media_type="text/javascript; charset=utf-8")
        if method == "POST" and path == self.webhook_path and self._subscriptions:
            delivery = await self._delivery(runtime, request)
            handle = self._subscriptions.get(delivery.type)
            if handle is not None:
                await handle(DeliveryContext(delivery, runtime.host))
            return Response(status_code=204)
        callback = next((c for c in self._callbacks if method == "POST" and c.path == path), None)
        if callback is not None:
            await callback.handle(DeliveryContext(await self._delivery(runtime, request), runtime.host))
            return Response(status_code=204)
        return await self._route(runtime, request)

    async def _route(self, runtime: _Runtime, request: Request) -> Response:
        path, method = request.url.path, request.method
        for route in self._routes:
            match = route.pattern.match(path) if route.method == method else None
            if match is not None:
                caller = await runtime.tokens.verify(_bearer(request), runtime.now())
                if not caller.holds(route.permission):
                    message = f"This needs the {route.permission} permission. Ask an admin to grant it."
                    return problem(403, "permission_required", message)
                params = {
                    name: unquote(value) for name, value in zip(route.names, match.groups(), strict=True)
                }
                return await route.handle(RouteContext(caller, params, request, runtime.host))
        return problem(404, "not_found", f"{self.id} has no {method} {path}.")

    async def _delivery(self, runtime: _Runtime, request: Request) -> Delivery:
        return runtime.deliveries.verify(dict(request.headers), await request.body(), runtime.now())

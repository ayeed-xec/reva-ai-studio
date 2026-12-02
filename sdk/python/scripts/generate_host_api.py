from __future__ import annotations

import json
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import cast

SDK = Path(__file__).resolve().parent.parent
DOCUMENT = SDK.parent.parent / "spec" / "plugin-protocol" / "host-api.openapi.json"
TARGET = SDK / "src" / "reva_studio" / "host_api.py"
METHODS = ("get", "put", "post", "delete", "patch")
ANNOTATIONS = {"description", "format", "pattern", "maxLength", "minLength", "minimum", "maximum", "summary"}

Schema = dict[str, object]

HEADER = '''from __future__ import annotations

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
'''

CLIENT = '''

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
'''


class UnsupportedError(Exception):
    """The OpenAPI document uses a construct this generator does not translate."""


@dataclass(frozen=True)
class Parameter:
    """One path or query parameter of an operation."""

    name: str
    location: str
    annotation: str


def _object(value: object, where: str) -> Schema:
    if not isinstance(value, dict):
        raise UnsupportedError(f"{where} is not an object")
    return cast("Schema", value)


def _reference(schema: Schema) -> str | None:
    ref = schema.get("$ref")
    if ref is None:
        return None
    match = re.fullmatch(r"#/components/(?:schemas|parameters|responses)/(\w+)", str(ref))
    if match is None:
        raise UnsupportedError(f"reference {ref} does not name a component")
    return match.group(1)


def _snake(name: str) -> str:
    return re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()


def annotation(schema: Schema, where: str) -> str:
    """The Python type for a schema."""
    reference = _reference(schema)
    if reference is not None:
        return reference
    kind = schema.get("type")
    unknown = set(schema) - ANNOTATIONS - {"type", "enum", "items", "additionalProperties"}
    if unknown:
        raise UnsupportedError(f"{where} uses {sorted(unknown)}")
    if kind is None:
        return "JsonValue"
    if "enum" in schema:
        values = cast("list[object]", schema["enum"])
        return f"Literal[{', '.join(json.dumps(value) for value in values)}]"
    if kind == "array":
        return f"list[{annotation(_object(schema.get('items'), where), where)}]"
    if kind == "object" and schema.get("additionalProperties") is True:
        return "dict[str, JsonValue]"
    primitives = {"string": "str", "integer": "int", "number": "float", "boolean": "bool"}
    if kind not in primitives:
        raise UnsupportedError(f"{where} has type {kind}")
    return primitives[str(kind)]


def render_schema(name: str, schema: Schema) -> str:
    """A TypedDict for one component schema."""
    if schema.get("type") != "object" or "properties" not in schema:
        raise UnsupportedError(f"schema {name} is not an object with properties")
    required = cast("list[str]", schema.get("required", []))
    summary = str(schema.get("description", f"The {name} object of the host API.")).rstrip(".")
    lines = [f"class {name}(TypedDict):", f'    """{summary}."""', ""]
    for field, value in _object(schema["properties"], name).items():
        kind = annotation(_object(value, f"{name}.{field}"), f"{name}.{field}")
        lines.append(f"    {field}: {kind}" if field in required else f"    {field}: NotRequired[{kind}]")
    return "\n".join(lines)


def _parameters(document: Schema, raw: object, where: str) -> list[Parameter]:
    found: list[Parameter] = []
    for entry in cast("list[object]", raw or []):
        parameter = _object(entry, where)
        reference = _reference(parameter)
        if reference is not None:
            shared = _object(_object(document["components"], "components")["parameters"], where)
            parameter = _object(shared[reference], reference)
        location = str(parameter["in"])
        if location not in {"path", "query"}:
            raise UnsupportedError(f"{where} has a {location} parameter")
        kind = annotation(_object(parameter["schema"], where), where)
        found.append(Parameter(str(parameter["name"]), location, kind))
    return found


def _success(operation: Schema, where: str) -> str:
    responses = _object(operation["responses"], where)
    status = next(code for code in responses if code.startswith("2"))
    content = _object(responses[status], where).get("content")
    if content is None:
        return "None"
    media = _object(_object(content, where).get("application/json"), where)
    return annotation(_object(media["schema"], where), where)


def _body(operation: Schema, where: str) -> str | None:
    request = operation.get("requestBody")
    if request is None:
        return None
    media = _object(_object(_object(request, where)["content"], where).get("application/json"), where)
    return annotation(_object(media["schema"], where), where)


def render_operation(document: Schema, path: str, method: str, shared: object) -> str:
    """An async HostClient method for one operation."""
    operation = _object(_object(document["paths"], "paths")[path], path)[method]
    operation = _object(operation, f"{method} {path}")
    where = f"{method.upper()} {path}"
    parameters = _parameters(document, shared, where) + _parameters(
        document, operation.get("parameters"), where
    )
    path_parameters = [parameter for parameter in parameters if parameter.location == "path"]
    queries = [parameter for parameter in parameters if parameter.location == "query"]
    body = _body(operation, where)
    returns = _success(operation, where)
    signature = ["self", *(f"{parameter.name}: {parameter.annotation}" for parameter in path_parameters)]
    if body is not None:
        signature.append(f"body: {body}")
    if queries:
        signature.append("*")
        signature.extend(f"{query.name}: {query.annotation} | None = None" for query in queries)
    url = path
    for parameter in path_parameters:
        url = url.replace(f"{{{parameter.name}}}", f"{{quote({parameter.name}, safe='')}}")
    arguments = [json.dumps(method.upper()), f'f"{url}"' if path_parameters else json.dumps(url)]
    if queries:
        arguments.append(
            f"params={{{', '.join(f'{json.dumps(query.name)}: {query.name}' for query in queries)}}}"
        )
    if body is not None:
        arguments.append("body=body")
    call = f"self._send({', '.join(arguments)})"
    summary = str(operation["summary"]).rstrip(".")
    lines = [
        f"    async def {_snake(str(operation['operationId']))}({', '.join(signature)}) -> {returns}:",
        f'        """{summary}."""',
    ]
    if returns == "None":
        lines.append(f"        await {call}")
    else:
        lines += [f"        response = await {call}", f'        return cast("{returns}", response.json())']
    return "\n".join(lines)


def render() -> str:
    """The host API module, formatted, for the current OpenAPI document."""
    document = _object(json.loads(DOCUMENT.read_text()), "document")
    schemas = _object(_object(document["components"], "components")["schemas"], "schemas")
    parts = [HEADER, *(render_schema(name, _object(schema, name)) for name, schema in schemas.items())]
    operations: list[str] = []
    for path, item in _object(document["paths"], "paths").items():
        entry = _object(item, path)
        operations.extend(
            render_operation(document, path, method, entry.get("parameters"))
            for method in METHODS
            if method in entry
        )
    source = "\n\n\n".join(parts) + CLIENT + "\n" + "\n\n".join(operations) + "\n"
    formatted = subprocess.run(
        [sys.executable, "-m", "ruff", "format", "--stdin-filename", str(TARGET), "-"],
        input=source,
        capture_output=True,
        text=True,
        check=True,
        cwd=SDK,
    )
    return formatted.stdout


if __name__ == "__main__":
    TARGET.write_text(render())

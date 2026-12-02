from __future__ import annotations

import os
from dataclasses import dataclass
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from collections.abc import Mapping

VARIABLES = (
    "STUDIO_HOST_URL",
    "STUDIO_EXTENSION_URL",
    "STUDIO_INSTALLATION_TOKEN",
    "STUDIO_WEBHOOK_SECRET",
    "PORT",
)
HIGHEST_PORT = 65535


@dataclass(frozen=True)
class Settings:
    """What an extension needs to reach the host and check what the host sends it."""

    host_url: str
    extension_url: str
    installation_token: str
    webhook_secrets: tuple[str, ...]
    port: int

    @classmethod
    def from_environment(cls, environment: Mapping[str, str] = os.environ) -> Settings:
        """The settings named by the protocol's environment variables."""
        missing = [name for name in VARIABLES if not environment.get(name)]
        if missing:
            names = ", ".join(missing)
            message = f"Set {names}; the admin console shows the values when it approves the installation."
            raise ValueError(message)
        port_text = environment["PORT"]
        if not port_text.isdigit() or not 1 <= int(port_text) <= HIGHEST_PORT:
            raise ValueError(f"PORT is {port_text}; set it to a port number between 1 and 65535.")
        return cls(
            host_url=environment["STUDIO_HOST_URL"].rstrip("/"),
            extension_url=environment["STUDIO_EXTENSION_URL"].rstrip("/"),
            installation_token=environment["STUDIO_INSTALLATION_TOKEN"],
            webhook_secrets=tuple(environment["STUDIO_WEBHOOK_SECRET"].split()),
            port=int(port_text),
        )

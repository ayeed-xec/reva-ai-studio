from __future__ import annotations

import os

import uvicorn

from lab_feedback.app import extension
from reva_studio import Settings

settings = Settings.from_environment()
uvicorn.run(extension.asgi(settings), host=os.environ.get("HOST", "127.0.0.1"), port=settings.port)

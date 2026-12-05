#!/usr/bin/env bash
# Start the Haru-4B voice demo on http://localhost:8998 (only this machine can open it).
# From another computer, use an SSH tunnel; see DEMO.md.
set -euo pipefail

DEMO_DIR="${HARU_DEMO_DIR:-$HOME/haru-demo}"
cd "$DEMO_DIR"

exec venv/bin/python -m haru.server \
  --hf-repo higurashi-ai/Haru-4B \
  --host 127.0.0.1 --port 8998 \
  --network-profile local \
  --max-sessions 1 \
  --language en

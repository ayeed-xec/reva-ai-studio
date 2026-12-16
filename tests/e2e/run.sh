#!/usr/bin/env bash
set -euo pipefail

usage="usage: DATABASE_URL=postgres://... tests/e2e/run.sh <studio-server binary> <web dist directory> <directory>"
server="${1:?$usage}"
web_dir="${2:?$usage}"
directory="${3:?$usage}"
here="$(cd "$(dirname "$0")" && pwd)"

directory="$(realpath -m "$directory")"
if [ ! -e "$directory/server.pid" ]; then
  trap 'kill "$(cat "$directory/server.pid" 2> /dev/null)" 2> /dev/null || true' EXIT
fi
"$here/host.sh" "$server" "$web_dir" "$directory"

status=0
E2E_DIR="$directory" E2E_ARTIFACTS="${E2E_ARTIFACTS:-$directory/artifacts}" npm --prefix "$here" test || status=$?
if [ "$status" -ne 0 ]; then
  echo "The journeys failed; the last lines of the server log follow" >&2
  tail -n 80 "$directory/server.log" >&2
fi
exit "$status"

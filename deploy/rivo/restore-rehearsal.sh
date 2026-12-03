#!/usr/bin/env bash
set -euo pipefail

base="$HOME/reva-studio"
config="${STUDIO_CONFIG:-$base/config/studio.toml}"
backups="${BACKUP_DIR:-$base/backups}"
port="${REHEARSAL_PORT:-18787}"
metrics_port="${REHEARSAL_METRICS_PORT:-19464}"
pg_socket_dir="${PG_SOCKET_DIR:-/tmp}"
pg_port="${PG_PORT:-5432}"
role=reva_studio
ready_wait=60

for tool in psql curl; do
  command -v "$tool" >/dev/null || { echo "$tool is not on PATH; add \$HOME/reva-studio/pg-bin to PATH." >&2; exit 1; }
done
[ -f "$config" ] || { echo "$config is missing." >&2; exit 1; }
[ -x "$base/current/bin/studio-backup" ] || { echo "$base/current/bin/studio-backup is missing; install a release that includes it." >&2; exit 1; }

archive="$(find "$backups" -maxdepth 1 -name 'studio-backup-*.tar' 2>/dev/null | sort | tail -n 1)"
[ -n "$archive" ] || { echo "There is no archive in $backups; run the backup first." >&2; exit 1; }

url_file="$(sed -n 's/^url_file *= *"\(.*\)"/\1/p' "$config" | head -n 1)"
production_url="$(tr -d '\n' < "$url_file")"
stamp="$(date -u +%Y%m%d%H%M%S)"
scratch="reva_studio_rehearsal_$stamp"
scratch_url="${production_url%/*}/$scratch"
work="$(mktemp -d "$base/rehearsal.XXXXXX")"
server_pid=""

psql_admin() {
  psql -X -q -v ON_ERROR_STOP=1 -h "$pg_socket_dir" -p "$pg_port" -d postgres "$@"
}

teardown() {
  status=$?
  if [ -n "$server_pid" ]; then
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
  fi
  psql_admin -c "DROP DATABASE IF EXISTS $scratch WITH (FORCE)" >/dev/null 2>&1 || echo "Could not drop the scratch database $scratch; drop it by hand." >&2
  rm -rf "$work"
  if [ "$status" -eq 0 ]; then
    echo "Restore rehearsal passed and the scratch copy is removed."
  else
    echo "Restore rehearsal FAILED; the scratch copy is removed." >&2
  fi
}
trap teardown EXIT

echo "Rehearsing the restore of $archive"
psql_admin -c "CREATE DATABASE $scratch OWNER $role"

"$base/current/bin/studio-backup" restore --archive "$archive" --database-url "$scratch_url" --blobs "$work/blobs" --config-dir "$work/restored-config" --secrets-dir "$work/restored-secrets"

(umask 077; printf '%s\n' "$scratch_url" > "$work/database_url")
awk -v listen="127.0.0.1:$port" -v metrics="127.0.0.1:$metrics_port" -v dburl="$work/database_url" -v blobs="$work/blobs" '
  /^\[/ { skip = ($0 == "[notifications]" || $0 ~ /^\[notifications\./) }
  skip { next }
  /^listen *=/ { print "listen = \"" listen "\""; next }
  /^metrics_listen *=/ { print "metrics_listen = \"" metrics "\""; next }
  /^url_file *=/ { print "url_file = \"" dburl "\""; next }
  /^root *=/ { print "root = \"" blobs "\""; next }
  { print }
' "$config" > "$work/studio.toml"

"$base/current/bin/studio-server" "$work/studio.toml" > "$work/server.log" 2>&1 &
server_pid=$!

ready=false
for _ in $(seq 1 "$ready_wait"); do
  if curl -fsS -o /dev/null "http://127.0.0.1:$port/readyz" 2>/dev/null; then
    ready=true
    break
  fi
  kill -0 "$server_pid" 2>/dev/null || break
  sleep 1
done
if [ "$ready" != true ]; then
  echo "The second studio-server did not pass /readyz on port $port within $ready_wait seconds; its log follows." >&2
  tail -n 30 "$work/server.log" >&2
  exit 1
fi
echo "The second studio-server passed /readyz on port $port."

"$base/current/bin/studio-backup" verify --archive "$archive" --database-url "$scratch_url"

#!/usr/bin/env bash
set -euo pipefail

base="$HOME/reva-studio"
config_dir="$base/config"
pgdata="$base/pgdata"
unit_dir="$HOME/.config/systemd/user"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
password_file="${1:-$config_dir/db_password}"
url_file="$config_dir/database_url"
role=reva_studio
database=reva_studio
port=5432
socket_dir=/tmp

[ "$(id -u)" -ne 0 ] || { echo "Run as the deploy user, not root; PostgreSQL refuses to run as root." >&2; exit 1; }

if [ -z "${PG_BIN:-}" ]; then
  echo "Set PG_BIN to the directory holding postgres, initdb, psql and pg_isready, for example: PG_BIN=\$HOME/miniconda3/envs/pg/bin $0" >&2
  exit 1
fi
for tool in postgres initdb psql pg_isready; do
  if [ ! -x "$PG_BIN/$tool" ]; then
    echo "$PG_BIN/$tool is missing or not executable." >&2
    exit 1
  fi
done

if [ ! -f "$password_file" ]; then
  echo "Write the database password into $password_file first (mode 0600), for example: openssl rand -hex 24" >&2
  exit 1
fi
if [ "$(stat -c %a "$password_file")" != "600" ]; then
  echo "$password_file must have mode 0600." >&2
  exit 1
fi
password="$(tr -d '\n' < "$password_file")"
if ! [[ "$password" =~ ^[A-Za-z0-9._~-]{16,}$ ]]; then
  echo "The password in $password_file must be at least 16 characters from A-Z a-z 0-9 . _ ~ - so it can sit in a connection URL unescaped." >&2
  exit 1
fi

export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
export DBUS_SESSION_BUS_ADDRESS="${DBUS_SESSION_BUS_ADDRESS:-unix:path=$XDG_RUNTIME_DIR/bus}"

install -d -m 0700 "$config_dir"
install -d -m 0755 "$unit_dir"
ln -sfn "$PG_BIN" "$base/pg-bin"

if [ ! -f "$pgdata/PG_VERSION" ]; then
  "$PG_BIN/initdb" -D "$pgdata" -E UTF8 --locale=C.UTF-8 --auth-local=peer --auth-host=scram-sha-256 >/dev/null
fi

install -m 0644 "$here/studio-pg.service" "$unit_dir/studio-pg.service"
systemctl --user daemon-reload
systemctl --user enable --now studio-pg.service

for _ in $(seq 1 30); do
  "$PG_BIN/pg_isready" -q -h "$socket_dir" -p "$port" && break
  sleep 1
done
"$PG_BIN/pg_isready" -q -h "$socket_dir" -p "$port" || {
  echo "PostgreSQL did not accept connections within 30 seconds; see: journalctl --user -u studio-pg.service" >&2
  exit 1
}

"$PG_BIN/psql" -X -q -v ON_ERROR_STOP=1 -h "$socket_dir" -p "$port" -d postgres <<SQL
SELECT 'CREATE ROLE $role LOGIN' WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = '$role')\gexec
ALTER ROLE $role PASSWORD '$password';
SELECT 'CREATE DATABASE $database OWNER $role' WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = '$database')\gexec
SQL

(umask 0177; printf 'postgres://%s:%s@127.0.0.1:%s/%s\n' "$role" "$password" "$port" "$database" > "$url_file")
chmod 0600 "$url_file"

PGPASSWORD="$password" "$PG_BIN/psql" -X -q -h 127.0.0.1 -p "$port" -U "$role" -d "$database" -c 'SELECT 1' >/dev/null
echo "PostgreSQL role and database $database are ready; the connection URL is in $url_file."

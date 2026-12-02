#!/usr/bin/env bash
set -euo pipefail

password_file="${1:-/etc/reva-studio/db_password}"
url_file=/etc/reva-studio/database_url
role=reva_studio
database=reva_studio

if [ "$(id -u)" -ne 0 ]; then
  echo "Run as root: sudo $0 [password-file]" >&2
  exit 1
fi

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

if ! dpkg -s postgresql >/dev/null 2>&1; then
  apt-get update
  DEBIAN_FRONTEND=noninteractive apt-get install -y postgresql
fi
systemctl enable --now postgresql

runuser -u postgres -- psql -X -q -v ON_ERROR_STOP=1 <<SQL
SELECT 'CREATE ROLE $role LOGIN' WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = '$role')\gexec
ALTER ROLE $role PASSWORD '$password';
SELECT 'CREATE DATABASE $database OWNER $role' WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = '$database')\gexec
SQL

port="$(runuser -u postgres -- psql -X -At -c 'SHOW port')"
install -d -m 0755 /etc/reva-studio
umask 0177
printf 'postgres://%s:%s@127.0.0.1:%s/%s\n' "$role" "$password" "$port" "$database" > "$url_file"
chmod 0600 "$url_file"

PGPASSWORD="$password" psql -X -q -h 127.0.0.1 -p "$port" -U "$role" -d "$database" -c 'SELECT 1' >/dev/null
echo "PostgreSQL role and database $database are ready; the connection URL is in $url_file."

#!/usr/bin/env bash
set -euo pipefail

usage="usage: DATABASE_URL=postgres://... tools/load/fake-host.sh <students> <directory>"
students="${1:?$usage}"
directory="${2:?$usage}"
database_url="${DATABASE_URL:?$usage}"
staff="${FAKE_STAFF:-0}"
plugins="${FAKE_PLUGINS:-chat}"

if ! [[ "$students" =~ ^[1-9][0-9]*$ ]]; then
  echo "students must be a whole number above zero, not '$students'" >&2
  exit 64
fi
if ! [[ "$staff" =~ ^[0-9]+$ ]]; then
  echo "FAKE_STAFF must be a whole number, not '$staff'" >&2
  exit 64
fi
if ! [[ "$plugins" =~ ^[a-z]+(,[a-z]+)*$ ]]; then
  echo "FAKE_PLUGINS must be plugin ids separated by commas, not '$plugins'" >&2
  exit 64
fi

mkdir -p "$directory/passwords"
directory="$(cd "$directory" && pwd)"
chmod 700 "$directory" "$directory/passwords"
umask 077
printf '%s\n' "$database_url" > "$directory/database_url"

{
  printf '[server]\nlisten = "127.0.0.1:8787"\nmetrics_listen = "127.0.0.1:9464"\npublic_url = "http://127.0.0.1:8787"\n\n'
  printf '[database]\nurl_file = "%s/database_url"\nmax_connections = 20\n\n' "$directory"
  printf '[inference]\nadapter = "fake"\n\n[metrics]\nadapter = "fake"\n\n[blobs]\nadapter = "fake"\n\n'
  printf '[plugins]\nenabled = ["%s"]\n\n[identity]\nadapter = "local"\n' "${plugins//,/\", \"}"
} > "$directory/studio.toml"

: > "$directory/accounts.toml"
for seat in $(seq 1 "$students"); do
  username="$(printf 'load-student-%03d' "$seat")"
  password="$(head -c 18 /dev/urandom | base64 | tr -d '/+=')"
  printf '%s\n' "$password" > "$directory/passwords/$username"
  printf '\n[[identity.accounts]]\nusername = "%s"\ndisplay_name = "Load Student %03d"\npersona = "student"\npassword_file = "%s/passwords/%s"\n' \
    "$username" "$seat" "$directory" "$username" >> "$directory/studio.toml"
  printf '[[account]]\nusername = "%s"\npassword = "%s"\n\n' "$username" "$password" >> "$directory/accounts.toml"
done

: > "$directory/staff-accounts.toml"
for seat in $(seq 1 "$staff"); do
  username="$(printf 'load-teacher-%03d' "$seat")"
  password="$(head -c 18 /dev/urandom | base64 | tr -d '/+=')"
  printf '%s\n' "$password" > "$directory/passwords/$username"
  printf '\n[[identity.accounts]]\nusername = "%s"\ndisplay_name = "Load Teacher %03d"\npersona = "faculty"\npassword_file = "%s/passwords/%s"\n' \
    "$username" "$seat" "$directory" "$username" >> "$directory/studio.toml"
  printf '[[account]]\nusername = "%s"\npassword = "%s"\n\n' "$username" "$password" >> "$directory/staff-accounts.toml"
done

echo "Wrote $directory/studio.toml and $directory/accounts.toml for $students students and $staff teachers"

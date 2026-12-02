#!/usr/bin/env bash
set -euo pipefail

usage="usage: DATABASE_URL=postgres://... tools/extensions/real-host.sh <studio-server binary> <directory>"
server="${1:?$usage}"
directory="${2:?$usage}"
database_url="${DATABASE_URL:?$usage}"
repository="$(cd "$(dirname "$0")/../.." && pwd)"
host="http://127.0.0.1:8787"

mkdir -p "$directory"
directory="$(cd "$directory" && pwd)"
chmod 700 "$directory"
umask 077
printf '%s\n' "$database_url" > "$directory/database_url"
openssl rand -hex 32 > "$directory/signing-key"
openssl rand -hex 32 > "$directory/extension-secret"
openssl rand -hex 18 > "$directory/admin-password"

cat > "$directory/studio.toml" <<EOF
[server]
listen = "127.0.0.1:8787"
metrics_listen = "127.0.0.1:9464"
public_url = "$host"

[database]
url_file = "$directory/database_url"

[plugins]
enabled = ["admin", "labs", "people"]

[inference]
adapter = "fake"

[metrics]
adapter = "fake"

[blobs]
adapter = "fake"

[identity]
adapter = "local"

[[identity.accounts]]
username = "extension-admin"
display_name = "Extension Admin"
persona = "admin"
password_file = "$directory/admin-password"

[extensions]
secret_file = "$directory/extension-secret"
signing_keys = [{ kid = "ci", seed_file = "$directory/signing-key" }]
EOF

pids=()
stop_all() {
  if [ "${#pids[@]}" -gt 0 ]; then
    kill "${pids[@]}" 2> /dev/null || true
  fi
}
trap stop_all EXIT

fail() {
  echo "$1" >&2
  for log in "$directory"/*.log; do
    echo "--- $log" >&2
    tail -n 50 "$log" >&2
  done
  exit 1
}

wait_for() {
  for _ in $(seq 1 60); do
    if curl -fsS "$1" > /dev/null 2>&1; then
      return 0
    fi
    sleep 1
  done
  fail "$1 did not answer within 60 seconds"
}

expect() {
  local expected="$1"
  shift
  local status
  status="$(curl -sS -o "$directory/answer" -w '%{http_code}' "$@")"
  if [ "$status" != "$expected" ]; then
    fail "expected $expected but got $status from curl $* : $(cat "$directory/answer")"
  fi
}

"$server" "$directory/studio.toml" > "$directory/server.log" 2>&1 &
pids+=("$!")
wait_for "$host/readyz"

jq -n --rawfile password "$directory/admin-password" \
  '{username: "extension-admin", password: ($password | rtrimstr("\n"))}' > "$directory/sign-in.json"
expect 204 -c "$directory/cookies" -H 'content-type: application/json' \
  --data-binary "@$directory/sign-in.json" "$host/api/auth/local/sign-in"

as_admin=(-b "$directory/cookies" -H 'content-type: application/json')

install_and_start() {
  local name="$1" manifest="$2"
  shift 2
  jq '{manifest: .}' "$manifest" > "$directory/$name-install.json"
  expect 201 "${as_admin[@]}" --data-binary "@$directory/$name-install.json" "$host/api/extensions/installations"
  local id
  id="$(jq -r .id "$directory/answer")"
  jq '{permissions: .permissions}' "$manifest" > "$directory/$name-approval.json"
  expect 200 "${as_admin[@]}" --data-binary "@$directory/$name-approval.json" \
    "$host/api/extensions/installations/$id/approval"
  cp "$directory/answer" "$directory/$name-approved.json"
  STUDIO_HOST_URL="$(jq -r .credentials.host_url "$directory/$name-approved.json")" \
    STUDIO_INSTALLATION_TOKEN="$(jq -r .credentials.installation_token "$directory/$name-approved.json")" \
    STUDIO_WEBHOOK_SECRET="$(jq -r .credentials.webhook_secret "$directory/$name-approved.json")" \
    "$@" > "$directory/$name.log" 2>&1 &
  pids+=("$!")
  wait_for "$(jq -r .base_url "$manifest")/healthz"
}

send_webhook() {
  local expected="$1" name="$2" timestamp="$3" secret="$4"
  local manifest="$5"
  local body signature
  body="$(jq -cn --arg installation "$(jq -r .installation.id "$directory/$name-approved.json")" --arg id "$(openssl rand -hex 16)" \
    '{id: $id, type: "labs.published", occurred_at: "2026-12-01T09:00:00Z", installation_id: $installation, data: {lab_id: "00000000-0000-0000-0000-000000000001", title: "CI lab"}}')"
  signature="$(printf '%s.%s' "$timestamp" "$body" | openssl dgst -sha256 -hmac "$secret" -hex | sed 's/^.*= //')"
  expect "$expected" -H 'content-type: application/json' -H "Studio-Webhook-Timestamp: $timestamp" \
    -H "Studio-Webhook-Signature: v1=$signature" --data-binary "$body" \
    "$(jq -r .base_url "$manifest")$(jq -r '.events[] | select(.event == "labs.published") | .path' "$manifest")"
}

check_extension() {
  local name="$1" manifest="$2"
  local id secret installation now
  id="$(jq -r .id "$manifest")"
  secret="$(jq -r .credentials.webhook_secret "$directory/$name-approved.json")"
  installation="$(jq -r .installation.id "$directory/$name-approved.json")"
  now="$(date +%s)"

  expect 200 "${as_admin[@]}" "$host/api/ext/$id/greeting"
  [ "$(jq -r .message "$directory/answer")" = "Hello, Extension Admin" ] || fail "$id greeted: $(cat "$directory/answer")"
  expect 200 "${as_admin[@]}" "$host/api/ext/$id/hello"
  expect 401 "$host/api/ext/$id/greeting"
  expect 401 -H "Authorization: Bearer not-a-token" "$(jq -r .base_url "$manifest")/greeting"

  send_webhook 401 "$name" "$now" "not-the-secret" "$manifest"
  send_webhook 401 "$name" "$((now - 600))" "$secret" "$manifest"
  send_webhook 200 "$name" "$now" "$secret" "$manifest"

  expect 200 "${as_admin[@]}" "$host/api/ext/$id/greeting"
  [ "$(jq -r .labs_published "$directory/answer")" = "1" ] || fail "$id did not count the delivery: $(cat "$directory/answer")"

  expect 200 "${as_admin[@]}" "$host/api/extensions/installations/$installation/calls"
  [ "$(jq '[.calls[] | select(.path | startswith("/api/ext/"))] | length' "$directory/answer")" = "3" ] \
    || fail "$id calls in the audit log: $(cat "$directory/answer")"
  echo "$id passed against the real host"
}

install_and_start hellopy "$repository/examples/python-hello/plugin.json" \
  python "$repository/examples/python-hello/hello.py"
install_and_start hellots "$repository/examples/typescript-hello/plugin.json" \
  node "$repository/examples/typescript-hello/dist/src/hello.js"

check_extension hellopy "$repository/examples/python-hello/plugin.json"
check_extension hellots "$repository/examples/typescript-hello/plugin.json"

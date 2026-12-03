#!/usr/bin/env bash
set -euo pipefail

usage="usage: DATABASE_URL=postgres://... extensions/real-host.sh <studio-server binary> <directory holding the extension binaries> <work directory>"
server="${1:?$usage}"
binaries="$(cd "${2:?$usage}" && pwd)"
directory="${3:?$usage}"
database_url="${DATABASE_URL:?$usage}"
repository="$(cd "$(dirname "$0")/.." && pwd)"
host="http://127.0.0.1:8787"

mkdir -p "$directory"
directory="$(cd "$directory" && pwd)"
chmod 700 "$directory"
umask 077
printf '%s\n' "$database_url" > "$directory/database_url"
openssl rand -hex 32 > "$directory/signing-key"
openssl rand -hex 32 > "$directory/extension-secret"
for account in teacher first-student second-student; do
  openssl rand -hex 18 > "$directory/$account-password"
done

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
username = "teacher"
display_name = "Meera Teacher"
persona = "admin"
password_file = "$directory/teacher-password"

[[identity.accounts]]
username = "first-student"
display_name = "Asha Student"
persona = "student"
password_file = "$directory/first-student-password"

[[identity.accounts]]
username = "second-student"
display_name = "Ravi Student"
persona = "student"
password_file = "$directory/second-student-password"

[extensions]
secret_file = "$directory/extension-secret"
signing_keys = [{ kid = "ci", seed_file = "$directory/signing-key" }]
EOF

stop_all() {
  for pid_file in "$directory"/*.pid; do
    [ -e "$pid_file" ] && kill "$(cat "$pid_file")" 2> /dev/null || true
  done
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

says() {
  grep -qF -- "$1" "$directory/answer" || fail "the answer does not say '$1': $(cat "$directory/answer")"
}

never_says() {
  if grep -qF -- "$1" "$directory/answer"; then
    fail "the answer should not say '$1': $(cat "$directory/answer")"
  fi
}

as() {
  local person="$1"
  shift
  expect "$@" -b "$directory/$person.cookies"
}

manifest_of() {
  printf '%s/extensions/%s/plugin.json' "$repository" "$1"
}

base_url_of() {
  jq -r .base_url "$(manifest_of "$1")"
}

"$server" "$directory/studio.toml" > "$directory/server.log" 2>&1 &
echo "$!" > "$directory/server.pid"
wait_for "$host/readyz"

for account in teacher first-student second-student; do
  jq -n --arg username "$account" --rawfile password "$directory/$account-password" \
    '{username: $username, password: ($password | rtrimstr("\n"))}' > "$directory/sign-in.json"
  expect 204 -c "$directory/$account.cookies" -H 'content-type: application/json' \
    --data-binary "@$directory/sign-in.json" "$host/api/auth/local/sign-in"
done

install_and_start() {
  local id="$1"
  local base_url installation
  base_url="$(base_url_of "$id")"
  "$binaries/$id" > "$directory/$id-waiting.log" 2>&1 &
  echo "$!" > "$directory/$id.pid"
  wait_for "$base_url/plugin.json"
  expect 404 "$base_url/healthz"

  jq -n --arg address "$base_url/plugin.json" '{manifest_url: $address}' > "$directory/$id-install.json"
  as teacher 201 -H 'content-type: application/json' --data-binary "@$directory/$id-install.json" \
    "$host/api/extensions/installations"
  installation="$(jq -r .id "$directory/answer")"
  jq '{permissions: .permissions}' "$(manifest_of "$id")" > "$directory/$id-approval.json"
  as teacher 200 -H 'content-type: application/json' --data-binary "@$directory/$id-approval.json" \
    "$host/api/extensions/installations/$installation/approval"
  cp "$directory/answer" "$directory/$id-approved.json"

  kill "$(cat "$directory/$id.pid")"
  STUDIO_HOST_URL="$(jq -r .credentials.host_url "$directory/$id-approved.json")" \
    STUDIO_INSTALLATION_TOKEN="$(jq -r .credentials.installation_token "$directory/$id-approved.json")" \
    STUDIO_WEBHOOK_SECRET="$(jq -r .credentials.webhook_secret "$directory/$id-approved.json")" \
    "$binaries/$id" > "$directory/$id.log" 2>&1 &
  echo "$!" > "$directory/$id.pid"
  wait_for "$base_url/healthz"
}

deliver() {
  local expected="$1" id="$2" type="$3" path="$4" data="$5" timestamp="${6:-$(date +%s)}" secret="${7:-}"
  local body signature
  [ -n "$secret" ] || secret="$(jq -r .credentials.webhook_secret "$directory/$id-approved.json")"
  body="$(jq -cn --arg installation "$(jq -r .installation.id "$directory/$id-approved.json")" \
    --arg id "$(openssl rand -hex 16)" --arg type "$type" --argjson data "$data" \
    '{id: $id, type: $type, occurred_at: "2026-12-01T09:00:00Z", installation_id: $installation, data: $data}')"
  signature="$(printf '%s.%s' "$timestamp" "$body" | openssl dgst -sha256 -hmac "$secret" -hex | sed 's/^.*= //')"
  expect "$expected" -H 'content-type: application/json' -H "Studio-Webhook-Timestamp: $timestamp" \
    -H "Studio-Webhook-Signature: v1=$signature" --data-binary "$body" "$(base_url_of "$id")$path"
}

check_labfeedback() {
  local page="$host/api/ext/labfeedback" lab="00000000-0000-0000-0000-0000000000a1"
  local published="{\"lab_id\": \"$lab\", \"title\": \"CI lab\"}"
  deliver 401 labfeedback labs.published /events/labs-published "$published" "$(date +%s)" not-the-secret
  deliver 401 labfeedback labs.published /events/labs-published "$published" "$(($(date +%s) - 600))"
  deliver 200 labfeedback labs.published /events/labs-published "$published"

  expect 401 "$page/feedback"
  expect 401 -H "Authorization: Bearer not-a-token" "$(base_url_of labfeedback)/feedback"
  as teacher 403 "$page/feedback"
  as first-student 403 "$page/results"
  as first-student 200 "$page/feedback"
  says "CI lab"
  says "studio-ext-request"

  as first-student 403 -H 'Sec-Fetch-Site: cross-site' -H 'Origin: null' --data-urlencode "lab=$lab" \
    --data-urlencode rating=4 "$page/feedback"
  says "cross_site_request"
  as first-student 403 -H 'Origin: https://elsewhere.example' --data-urlencode "lab=$lab" \
    --data-urlencode rating=4 "$page/feedback"
  says "cross_site_request"
  as first-student 200 -H 'Sec-Fetch-Site: same-origin' -H "Origin: $host" --data-urlencode "lab=$lab" \
    --data-urlencode rating=4 --data-urlencode "comment=Clear steps" "$page/feedback"
  says "Your feedback on CI lab is saved."
  as second-student 200 --data-urlencode "lab=$lab" --data-urlencode rating=5 "$page/feedback"
  as second-student 200 --data-urlencode "lab=$lab" "$page/feedback"
  says "Pick a rating from 1 to 5"

  as teacher 200 "$page/results"
  says "4.5 out of 5</strong> from 2 students"
  says "Clear steps"
  never_says "Asha Student"
  as teacher 200 "$page/results?names=shown"
  says "Asha Student"
  echo "labfeedback passed against the real host"
}

check_notices() {
  local page="$host/api/ext/notices" installation
  as first-student 200 "$page/notices"
  says "No notices right now. When a teacher posts one, it appears here."
  never_says "Post a notice"
  as first-student 403 --data-urlencode "text=Not mine to post" --data-urlencode show_for=7 "$page/notices"

  as teacher 200 --data-urlencode "text=Lab 3 moves to Friday." --data-urlencode show_for=7 "$page/notices"
  says "Your notice is posted."
  as first-student 200 "$page/notices"
  says "Lab 3 moves to Friday."
  says "Posted by Meera Teacher"
  never_says "Remove"

  deliver 401 notices schedule.remove_expired /schedules/remove-expired '{"scheduled_for": "2026-12-01T01:00:00Z"}' \
    "$(date +%s)" not-the-secret
  deliver 200 notices schedule.remove_expired /schedules/remove-expired '{"scheduled_for": "2026-12-01T01:00:00Z"}'
  as second-student 200 "$page/notices"
  says "Lab 3 moves to Friday."

  installation="$(jq -r .installation.id "$directory/notices-approved.json")"
  as teacher 200 "$host/api/extensions/installations/$installation/calls"
  jq -e '[.calls[] | select(.path == "/api/extensions/v1/events")] | length == 1' "$directory/answer" > /dev/null \
    || fail "notices did not publish notices.posted: $(cat "$directory/answer")"
  echo "notices passed against the real host"
}

check_officehours() {
  local page="$host/api/ext/officehours" tomorrow session
  tomorrow="$(jq -rn 'now + 86400 | strftime("%Y-%m-%d")')"
  as first-student 403 "$page/myhours"
  as teacher 200 --data-urlencode "date=$tomorrow" --data-urlencode starts=14:00 --data-urlencode ends=15:00 \
    --data-urlencode "place=Room 204" "$page/publish"
  says "Students can book times now."

  as first-student 200 "$page/officehours"
  says "Meera Teacher, "
  session="$(grep -o 'name="session" value="[^"]*"' "$directory/answer" | head -n 1 | sed 's/.*value="//; s/"$//')"
  [ -n "$session" ] || fail "the student page offers no office hours: $(cat "$directory/answer")"

  as first-student 200 --data-urlencode "session=$session" --data-urlencode spot=1 "$page/book"
  says "You are booked for"
  as second-student 200 --data-urlencode "session=$session" --data-urlencode spot=1 "$page/book"
  says "That time is not free any more."
  as teacher 200 "$page/myhours"
  says "<td class=\"number\">14:15</td><td>Asha Student</td>"

  as first-student 200 --data-urlencode "session=$session" "$page/cancel"
  says "Your booking is cancelled."
  as second-student 200 --data-urlencode "session=$session" --data-urlencode spot=1 "$page/book"
  as teacher 200 "$page/myhours"
  says "<td class=\"number\">14:15</td><td>Ravi Student</td>"
  echo "officehours passed against the real host"
}

for id in labfeedback notices officehours; do
  install_and_start "$id"
done

check_labfeedback
check_notices
check_officehours

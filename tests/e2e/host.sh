#!/usr/bin/env bash
set -euo pipefail

usage="usage: DATABASE_URL=postgres://... tests/e2e/host.sh <studio-server binary> <web dist directory> <directory>"
server="${1:?$usage}"
web_dir="${2:?$usage}"
directory="${3:?$usage}"
database_url="${DATABASE_URL:?$usage}"
students="${E2E_STUDENTS:-40}"
host="http://127.0.0.1:8787"
database_name="${database_url##*/}"
database_name="${database_name%%\?*}"
if [[ "$database_name" != *e2e* ]] && [ "${E2E_ALLOW_DB:-}" != 1 ]; then
  echo "refusing to run the journeys against database '$database_name': its name must contain e2e, or set E2E_ALLOW_DB=1" >&2
  exit 64
fi
plugins='["access", "admin", "chat", "gateway", "grading", "insights", "labs", "monitoring", "notebooks", "notifications", "people", "planner"]'

if [ -e "$directory" ] && [ -n "$(ls -A "$directory" 2>/dev/null)" ]; then
  echo "$directory already exists and is not empty; give a new directory" >&2
  exit 73
fi
mkdir -p "$directory/passwords" "$directory/notebook-assets"
directory="$(cd "$directory" && pwd)"
web_dir="$(cd "$web_dir" && pwd)"
chmod 700 "$directory" "$directory/passwords"
umask 077
printf '%s\n' "$database_url" > "$directory/database_url"
mkdir -p "$directory/notebook-assets/lab"
printf '{"jupyter-config-data": {"appName": "Notebook stand-in"}}\n' > "$directory/notebook-assets/jupyter-lite.json"
printf '<!doctype html><title>Notebook stand-in</title><p>Notebook stand-in</p>\n' > "$directory/notebook-assets/lab/index.html"

cat > "$directory/studio.toml" <<TOML
[server]
listen = "127.0.0.1:8787"
metrics_listen = "127.0.0.1:9464"
public_url = "$host"
web_dir = "$web_dir"

[database]
url_file = "$directory/database_url"
max_connections = 20

[inference]
adapter = "fake"

[metrics]
adapter = "fake"

[blobs]
adapter = "fake"

[plugins]
enabled = $plugins

[notebooks]
browser_assets = "$directory/notebook-assets"

[compute]
adapter = "fake"
namespaces = ["e2e"]

[grading]
adapter = "fake"

[identity]
adapter = "local"
TOML

accounts="["
add_account() {
  local username="$1" display="$2" persona="$3" role="$4"
  local password
  password="$(openssl rand -hex 16)"
  printf '%s\n' "$password" > "$directory/passwords/$username"
  printf '\n[[identity.accounts]]\nusername = "%s"\ndisplay_name = "%s"\npersona = "%s"\npassword_file = "%s/passwords/%s"\n' \
    "$username" "$display" "$persona" "$directory" "$username" >> "$directory/studio.toml"
  [ "$accounts" = "[" ] || accounts+=","
  accounts+="$(jq -cn --arg u "$username" --arg p "$password" --arg d "$display" --arg r "$role" \
    '{username: $u, password: $p, display_name: $d, role: $r}')"
}

add_account e2e-admin "Journey Admin" admin admin
add_account e2e-mentor-1 "Journey Mentor One" faculty mentor
add_account e2e-mentor-2 "Journey Mentor Two" faculty mentor
for seat in $(seq 1 "$students"); do
  add_account "$(printf 'e2e-student-%03d' "$seat")" "$(printf 'Journey Student %03d' "$seat")" student student
done
add_account e2e-loner "Journey Loner" student loner
add_account e2e-leaver "Journey Leaver" student leaver
printf '%s]\n' "$accounts" > "$directory/accounts.json"

{
  printf 'roll_number,name,email\n'
  for seat in $(seq 1 "$students"); do
    printf 'E2E%03d,Journey Student %03d,e2e-student-%03d@journeys.invalid\n' "$seat" "$seat" "$seat"
  done
} > "$directory/roster.csv"

"$server" "$directory/studio.toml" > "$directory/server.log" 2>&1 &
echo "$!" > "$directory/server.pid"
ready=false
for _ in $(seq 1 60); do
  if ! kill -0 "$(cat "$directory/server.pid")" 2> /dev/null; then
    break
  fi
  if curl -fsS "$host/readyz" > /dev/null 2>&1; then
    ready=true
    break
  fi
  sleep 1
done
if [ "$ready" != true ]; then
  echo "studio-server did not pass /readyz within 60 seconds; its log follows" >&2
  cat "$directory/server.log" >&2
  exit 1
fi

psql "$database_url" -v ON_ERROR_STOP=1 -q <<SQL
UPDATE users SET email = local_accounts.username || '@journeys.invalid'
FROM local_accounts
WHERE local_accounts.user_id = users.id AND local_accounts.username LIKE 'e2e-%' AND users.email IS NULL;
INSERT INTO planner_gpus (id, node, gpu_index, memory_gb, role) VALUES
  ('e2e-lab-a', 'e2e-node', 0, 96, 'student_lab'),
  ('e2e-lab-b', 'e2e-node', 1, 96, 'student_lab'),
  ('e2e-research', 'e2e-node', 2, 96, 'research'),
  ('e2e-answers', 'e2e-node', 3, 96, 'ai_answers')
ON CONFLICT DO NOTHING;
INSERT INTO planner_shares (id, gpu_id, share_index, memory_gb)
SELECT gpu.id || '-' || share, gpu.id, share, 24
FROM (VALUES ('e2e-lab-a'), ('e2e-lab-b')) AS gpu (id), generate_series(0, 3) AS share
ON CONFLICT DO NOTHING;
SQL
echo "studio-server is ready at $host; accounts in $directory/accounts.json"

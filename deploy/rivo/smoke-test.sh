#!/usr/bin/env bash
set -uo pipefail

base_url="${1:-http://127.0.0.1:8787}"
account_file="${SMOKE_ACCOUNT_FILE:-}"
failures=0

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
chmod 0700 "$work"

pass() { echo "ok    $1"; }
fail() { echo "FAIL  $1" >&2; failures=$((failures + 1)); }

status_of() {
  curl -sS -o /dev/null -w '%{http_code}' --max-time 15 "$@" 2>/dev/null || echo 000
}

expect_status() {
  local want="$1" label="$2"
  shift 2
  local got
  got="$(status_of "$@")"
  if [ "$got" = "$want" ]; then pass "$label"; else fail "$label (wanted $want, got $got)"; fi
}

expect_status 200 "/readyz answers 200" "$base_url/readyz"
expect_status 200 "/ serves the web app" "$base_url/"

headers="$(curl -sS -D - -o /dev/null --max-time 15 "$base_url/" 2>/dev/null | tr -d '\r')"
for name in Content-Security-Policy X-Content-Type-Options Referrer-Policy; do
  if printf '%s\n' "$headers" | grep -qi "^$name:"; then pass "header $name is present"; else fail "header $name is missing"; fi
done
case "$base_url" in
  https://*)
    for name in Strict-Transport-Security X-Frame-Options; do
      if printf '%s\n' "$headers" | grep -qi "^$name:"; then pass "header $name is present"; else fail "header $name is missing"; fi
    done
    ;;
esac

expect_status 401 "/api/auth/me answers 401 without a session" "$base_url/api/auth/me"
expect_status 401 "/api/chat/models answers 401 without a session" "$base_url/api/chat/models"
expect_status 401 "/api/chat/completions answers 401 without a session" -X POST \
  -H 'Content-Type: application/json' --data '{}' "$base_url/api/chat/completions"

if [ -z "$account_file" ]; then
  echo "skip  chat streaming (set SMOKE_ACCOUNT_FILE to a file holding a test username on line 1 and its password on line 2)"
elif [ ! -f "$account_file" ]; then
  fail "chat streaming: $account_file does not exist"
elif [ "$(stat -c %a "$account_file" 2>/dev/null || stat -f %Lp "$account_file")" != 600 ]; then
  fail "chat streaming: $account_file must have mode 0600"
else
  user="$(sed -n 1p "$account_file")"
  pass_word="$(sed -n 2p "$account_file")"
  (umask 0177; jq -n --arg u "$user" --arg p "$pass_word" '{username:$u,password:$p}' > "$work/signin.json" 2>/dev/null) \
    || (umask 0177; printf '{"username":"%s","password":"%s"}' "$user" "$pass_word" > "$work/signin.json")
  unset pass_word
  code="$(curl -sS -o /dev/null -D "$work/signin.headers" -w '%{http_code}' --max-time 30 -X POST \
    -H 'Content-Type: application/json' --data @"$work/signin.json" "$base_url/api/auth/local/sign-in" 2>/dev/null || echo 000)"
  cookie="$(tr -d '\r' < "$work/signin.headers" | sed -n 's/^[Ss]et-[Cc]ookie: \(__Host-studio_session=[^;]*\).*/\1/p' | sed -n 1p)"
  if [ "$code" != 204 ] || [ -z "$cookie" ]; then
    fail "chat streaming: sign-in with the test account failed (HTTP $code)"
  else
    (umask 0177; printf 'Cookie: %s\n' "$cookie" > "$work/session.header")
    model="$(curl -sS --max-time 15 -H @"$work/session.header" "$base_url/api/chat/models" 2>/dev/null \
      | grep -o '"id":"[^"]*"' | sed -n 1p | sed 's/^"id":"\(.*\)"$/\1/')"
    if [ -z "$model" ]; then
      fail "chat streaming: the test account sees no chat model"
    else
      printf '{"model":"%s","messages":[{"role":"user","content":"Say hello in one short sentence."}]}' "$model" > "$work/chat.json"
      curl -sS -N --max-time 90 -D "$work/chat.headers" -o "$work/chat.body" -X POST \
        -H @"$work/session.header" -H 'Content-Type: application/json' --data @"$work/chat.json" \
        "$base_url/api/chat/completions" 2>/dev/null
      if grep -qi '^content-type: *text/event-stream' "$work/chat.headers" \
        && grep -q '^event: token' "$work/chat.body" && grep -q '^event: done' "$work/chat.body"; then
        pass "chat streams tokens and finishes"
      else
        fail "chat did not stream a complete answer"
      fi
    fi
    curl -sS -o /dev/null --max-time 15 -X POST -H @"$work/session.header" "$base_url/api/auth/sign-out" 2>/dev/null || true
  fi
fi

if [ "$failures" -ne 0 ]; then
  echo "$failures check(s) failed." >&2
  exit 1
fi
echo "All checks passed."

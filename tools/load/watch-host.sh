#!/usr/bin/env bash
set -euo pipefail

usage="usage: tools/load/watch-host.sh <https://host> <seconds> <log.csv> [namespace]"
host="${1:?$usage}"
seconds="${2:?$usage}"
log="${3:?$usage}"
namespace="${4:-}"

if ! [[ "$seconds" =~ ^[1-9][0-9]*$ ]]; then
  echo "seconds must be a whole number above zero, not '$seconds'" >&2
  exit 64
fi

printf 'time_utc,readyz_status,readyz_seconds,not_running_pods\n' > "$log"
ends=$(( $(date +%s) + seconds ))
failures=0
first_failure=""
last_failure=""
while [ "$(date +%s)" -lt "$ends" ]; do
  now="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  result="$(curl -s -o /dev/null -w '%{http_code},%{time_total}' --max-time 10 "$host/readyz" || true)"
  status="${result%%,*}"
  [ -n "$status" ] || status="000"
  pods="-"
  if [ -n "$namespace" ] && command -v kubectl > /dev/null; then
    pods="$(kubectl -n "$namespace" get pods --no-headers 2>/dev/null | awk '$3 != "Running" && $3 != "Completed" {n++} END {print n+0}')"
  fi
  printf '%s,%s,%s\n' "$now" "$result" "$pods" >> "$log"
  if [ "$status" != "200" ]; then
    failures=$((failures + 1))
    [ -n "$first_failure" ] || first_failure="$now"
    last_failure="$now"
  fi
  sleep 1
done

echo "readyz failed $failures times; first $first_failure, last $last_failure (empty means never)"
echo "log written to $log"

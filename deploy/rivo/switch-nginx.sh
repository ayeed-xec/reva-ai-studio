#!/usr/bin/env bash
set -euo pipefail

available=/etc/nginx/sites-available
enabled=/etc/nginx/sites-enabled
site=reva-studio.conf
state=/etc/reva-studio/nginx-previous-site
source_conf=/opt/reva-studio/current/deploy/nginx/$site
host=rivo.race.reva.edu.in

[ "$(id -u)" -eq 0 ] || { echo "Run as root: sudo $0 [old-site-name]" >&2; exit 1; }

if [ -e "$state" ]; then
  echo "A cut-over is already recorded in $state; run rollback-nginx.sh first." >&2
  exit 1
fi

if ! curl -fsS -o /dev/null http://127.0.0.1:8080/readyz; then
  echo "studio-server does not pass /readyz on 127.0.0.1:8080; install a release first." >&2
  exit 1
fi

if [ ! -f "$available/$site" ]; then
  install -m 0644 "$source_conf" "$available/$site"
fi
if grep -q '__SSL_' "$available/$site"; then
  echo "Replace the __SSL_ placeholders in $available/$site with the certificate paths of the existing site, then run this again." >&2
  exit 1
fi

if [ $# -ge 1 ]; then
  old="$1"
else
  matches="$(grep -lE "server_name[^;]*[[:space:]]${host}[[:space:];]" "$enabled"/* 2>/dev/null || true)"
  if [ "$(printf '%s\n' "$matches" | grep -c .)" -ne 1 ]; then
    echo "Could not pick the existing site for $host; pass its name in $enabled as the argument." >&2
    exit 1
  fi
  old="$(basename "$matches")"
fi
if [ ! -L "$enabled/$old" ]; then
  echo "$enabled/$old is not a symlink into $available; this script only swaps symlinks." >&2
  exit 1
fi
old_target="$(readlink "$enabled/$old")"

restore() {
  rm -f "$enabled/$site"
  ln -s "$old_target" "$enabled/$old"
  rm -f "$state"
}

printf '%s\n%s\n' "$old" "$old_target" > "$state"
rm "$enabled/$old"
ln -s "$available/$site" "$enabled/$site"

if ! nginx -t; then
  restore
  echo "nginx -t rejected $site; the previous site is back in place." >&2
  exit 1
fi
systemctl reload nginx

serving=false
for _ in $(seq 1 10); do
  if curl -fsS --resolve "$host:443:127.0.0.1" "https://$host/" | cmp -s - /opt/reva-studio/current/web/index.html; then
    serving=true
    break
  fi
  sleep 1
done
if [ "$serving" != true ]; then
  restore
  nginx -t && systemctl reload nginx
  echo "https://$host/ did not return the REVA AI Studio page after the switch; the previous site is back in place." >&2
  exit 1
fi

echo "nginx now serves REVA AI Studio from $site; $old is disabled but its file is kept."

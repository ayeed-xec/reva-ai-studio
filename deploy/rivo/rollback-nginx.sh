#!/usr/bin/env bash
set -euo pipefail

available=/etc/nginx/sites-available
enabled=/etc/nginx/sites-enabled
site=reva-studio.conf
state=/etc/reva-studio/nginx-previous-site

[ "$(id -u)" -eq 0 ] || { echo "Run as root: sudo $0" >&2; exit 1; }

if [ ! -f "$state" ]; then
  echo "No cut-over is recorded in $state; there is nothing to roll back." >&2
  exit 1
fi
old="$(sed -n 1p "$state")"
old_target="$(sed -n 2p "$state")"

if [ -e "$enabled/$old" ] || [ -L "$enabled/$old" ]; then
  echo "$enabled/$old already exists; resolve it by hand before rolling back." >&2
  exit 1
fi

rm -f "$enabled/$site"
ln -s "$old_target" "$enabled/$old"

if ! nginx -t; then
  rm "$enabled/$old"
  ln -s "$available/$site" "$enabled/$site"
  echo "nginx -t rejected the previous site; REVA AI Studio is still being served." >&2
  exit 1
fi
systemctl reload nginx
rm "$state"

echo "nginx serves the previous site $old again; $site is disabled but its file is kept."

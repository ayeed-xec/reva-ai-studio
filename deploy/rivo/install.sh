#!/usr/bin/env bash
set -euo pipefail

base="$HOME/reva-studio"
config_dir="$base/config"
unit_dir="$HOME/.config/systemd/user"
ready_url=http://127.0.0.1:8787/readyz
keep=3

usage() {
  echo "Usage: $0 <reva-studio-VERSION.tar.gz> | --rollback" >&2
  exit 2
}

[ "$(id -u)" -ne 0 ] || { echo "Run as the deploy user, not root; everything lives under \$HOME." >&2; exit 1; }
[ $# -ge 1 ] || usage

export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
export DBUS_SESSION_BUS_ADDRESS="${DBUS_SESSION_BUS_ADDRESS:-unix:path=$XDG_RUNTIME_DIR/bus}"

case "$1" in
  --rollback)
    [ $# -eq 1 ] || usage
    if ! release="$(readlink -e "$base/previous")"; then
      echo "There is no previous release to roll back to." >&2
      exit 1
    fi
    version="$(basename "$release")"
    ;;
  *)
    [ $# -eq 1 ] && [ -f "$1" ] || usage
    tarball="$(readlink -f "$1")"
    top="$(tar -tzf "$tarball" | sed -n 1p)"
    top="${top%%/*}"
    version="${top#reva-studio-}"
    release="$base/releases/$version"
    ;;
esac
if ! [[ "$version" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]]; then
  echo "The release version '$version' may only use letters, digits, '.', '_' and '-'." >&2
  exit 1
fi

if [ ! -f "$config_dir/database_url" ]; then
  echo "$config_dir/database_url is missing; run postgres-setup.sh first (see deploy/rivo/README.md)." >&2
  exit 1
fi

install -d -m 0700 "$config_dir" "$base/data"
install -d -m 0755 "$base/releases" "$unit_dir"
find "$config_dir" -type f -exec chmod 0600 {} +

if [ -n "${tarball:-}" ] && [ ! -d "$release" ]; then
  partial="$base/releases/.$version.partial"
  rm -rf "$partial"
  mkdir "$partial"
  tar -xzf "$tarball" -C "$partial" --strip-components=1
  mv "$partial" "$release"
fi
if [ ! -x "$release/bin/studio-server" ]; then
  echo "$release has no bin/studio-server; it is not an installed release." >&2
  exit 1
fi

if [ ! -f "$config_dir/studio.toml" ]; then
  sed "s#__HOME__#$HOME#g" "$release/deploy/studio.toml.example" > "$config_dir/studio.toml"
  chmod 0600 "$config_dir/studio.toml"
fi

if [ -n "${tarball:-}" ] && ! "$release/bin/studio-server" --check-config "$config_dir/studio.toml"; then
  echo "Release $version rejects $config_dir/studio.toml; nothing was changed and the running release is untouched. Fix the config and run install.sh again." >&2
  exit 1
fi

install -m 0644 "$release/deploy/studio-pg.service" "$release/deploy/studio-server.service" "$unit_dir/"
systemctl --user daemon-reload
systemctl --user enable studio-pg.service studio-server.service
systemctl --user restart studio-pg.service

current_target="$(readlink -e "$base/current" || true)"
previous_target="$(readlink -e "$base/previous" || true)"
if [ -n "$current_target" ] && [ "$current_target" != "$release" ]; then
  ln -sfn "$current_target" "$base/previous.new"
  mv -T "$base/previous.new" "$base/previous"
fi
ln -sfn "$release" "$base/current.new"
mv -T "$base/current.new" "$base/current"
systemctl --user restart studio-server.service

ready=false
for _ in $(seq 1 60); do
  if curl -fsS -o /dev/null "$ready_url" 2>/dev/null; then
    ready=true
    break
  fi
  sleep 1
done

if [ "$ready" != true ]; then
  echo "studio-server did not pass $ready_url within 60 seconds." >&2
  journalctl --user -u studio-server.service -n 30 --no-pager >&2 || true
  if [ -n "$current_target" ] && [ -d "$current_target" ] && [ "$current_target" != "$release" ]; then
    ln -sfn "$current_target" "$base/current.new"
    mv -T "$base/current.new" "$base/current"
    if [ -n "$previous_target" ]; then
      ln -sfn "$previous_target" "$base/previous.new"
      mv -T "$base/previous.new" "$base/previous"
    else
      rm -f "$base/previous"
    fi
    systemctl --user restart studio-server.service
    echo "Restored the previous release $(basename "$current_target")." >&2
  fi
  exit 1
fi

pinned="$(readlink -e "$base/current") $(readlink -e "$base/previous" || true)"
find "$base/releases" -mindepth 1 -maxdepth 1 -type d -not -name '.*' -printf '%T@ %p\n' \
  | sort -rn | tail -n +$((keep + 1)) | cut -d' ' -f2- \
  | while read -r old; do
      case " $pinned " in
        *" $(readlink -e "$old") "*) ;;
        *) rm -rf "$old" ;;
      esac
    done

echo "REVA AI Studio $version is running; the previous release is $(basename "$(readlink -e "$base/previous" || echo none)")."

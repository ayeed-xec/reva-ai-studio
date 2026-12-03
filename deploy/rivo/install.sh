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

if [ "$1" != --rollback ] && command -v loginctl >/dev/null 2>&1 \
  && [ "$(loginctl show-user "$(id -un)" -p Linger 2>/dev/null)" != 'Linger=yes' ]; then
  echo "Lingering is not enabled for $(id -un), so the services would stop when you log out." >&2
  echo "Ask the host administrator to run: sudo loginctl enable-linger $(id -un)" >&2
  echo "Then run this script again." >&2
  exit 1
fi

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

install -d -m 0700 "$config_dir" "$base/data" "$base/secrets"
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

if [ ! -f "$config_dir/database_url" ]; then
  if [ ! -f "$config_dir/db_password" ]; then
    command -v openssl >/dev/null 2>&1 || { echo "openssl is needed to create the database password." >&2; exit 1; }
    (umask 0177; openssl rand -hex 24 > "$config_dir/db_password")
  fi
  "$release/deploy/postgres-setup.sh"
fi

if [ ! -f "$config_dir/studio.toml" ]; then
  sed "s#__HOME__#$HOME#g" "$release/deploy/studio.toml.example" > "$config_dir/studio.toml"
  chmod 0600 "$config_dir/studio.toml"
  if [ ! -f "$base/secrets/emergency_admin_password" ]; then
    command -v openssl >/dev/null 2>&1 || { echo "openssl is needed to create the emergency administrator password." >&2; exit 1; }
    (umask 0177; openssl rand -base64 24 > "$base/secrets/emergency_admin_password")
    echo "The emergency administrator is studio.emergency; its password is in $base/secrets/emergency_admin_password. Keep a copy somewhere safe."
  fi
fi

if [ -n "${tarball:-}" ] && ! "$release/bin/studio-server" --check-config "$config_dir/studio.toml"; then
  echo "Release $version rejects $config_dir/studio.toml; nothing was changed and the running release is untouched. Fix the config and run install.sh again." >&2
  exit 1
fi

units_changed=false
for unit in studio-pg.service studio-server.service; do
  if ! cmp -s "$release/deploy/$unit" "$unit_dir/$unit"; then
    install -m 0644 "$release/deploy/$unit" "$unit_dir/$unit"
    units_changed=true
  fi
done
if [ "$units_changed" = true ]; then
  systemctl --user daemon-reload
fi
systemctl --user enable studio-pg.service studio-server.service 2>/dev/null
if [ "$units_changed" = true ]; then
  systemctl --user restart studio-pg.service
else
  systemctl --user start studio-pg.service
fi

current_target="$(readlink -e "$base/current" || true)"
previous_target="$(readlink -e "$base/previous" || true)"
if [ "$current_target" != "$release" ] || [ "$units_changed" = true ] \
  || ! systemctl --user is-active --quiet studio-server.service; then
  if [ -n "$current_target" ] && [ "$current_target" != "$release" ]; then
    ln -sfn "$current_target" "$base/previous.new"
    mv -T "$base/previous.new" "$base/previous"
  fi
  ln -sfn "$release" "$base/current.new"
  mv -T "$base/current.new" "$base/current"
  systemctl --user restart studio-server.service
fi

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

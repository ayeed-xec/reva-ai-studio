#!/usr/bin/env bash
set -euo pipefail

base=/opt/reva-studio
config_dir=/etc/reva-studio
data_dir=/var/lib/reva-studio
unit=studio-server.service
ready_url=http://127.0.0.1:8080/readyz
keep=3

usage() {
  echo "Usage: $0 <reva-studio-VERSION.tar.gz> | --release VERSION" >&2
  exit 2
}

[ "$(id -u)" -eq 0 ] || { echo "Run as root: sudo $0 ..." >&2; exit 1; }
[ $# -ge 1 ] || usage

case "$1" in
  --release)
    [ $# -eq 2 ] || usage
    version="$2"
    ;;
  *)
    [ $# -eq 1 ] && [ -f "$1" ] || usage
    tarball="$(readlink -f "$1")"
    top="$(tar -tzf "$tarball" | sed -n 1p)"
    top="${top%%/*}"
    version="${top#reva-studio-}"
    ;;
esac
if ! [[ "$version" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]]; then
  echo "The release version '$version' may only use letters, digits, '.', '_' and '-'." >&2
  exit 1
fi
release="$base/releases/$version"

for required in "$config_dir/studio.toml" "$config_dir/database_url"; do
  if [ ! -f "$required" ]; then
    echo "$required is missing; follow 'First install' in deploy/rivo/README.md." >&2
    exit 1
  fi
done

getent group reva-studio >/dev/null || groupadd --system reva-studio
getent passwd reva-studio >/dev/null || useradd --system --gid reva-studio --home-dir "$data_dir" \
  --no-create-home --shell /usr/sbin/nologin reva-studio

install -d -m 0755 "$base/releases"
install -d -m 0750 -o reva-studio -g reva-studio "$data_dir"
chown root:reva-studio "$config_dir/studio.toml"
chmod 0640 "$config_dir/studio.toml"
for secret in "$config_dir"/*; do
  case "$(basename "$secret")" in
    studio.toml | db_password | nginx-previous-site) continue ;;
  esac
  chown reva-studio:reva-studio "$secret"
  chmod 0600 "$secret"
done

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

install -m 0644 "$release/deploy/$unit" "/etc/systemd/system/$unit"
systemctl daemon-reload
systemctl enable "$unit"

current_target="$(readlink -e "$base/current" || true)"
if [ -n "$current_target" ] && [ "$current_target" != "$(readlink -e "$release")" ]; then
  ln -sfn "$current_target" "$base/previous.new"
  mv -T "$base/previous.new" "$base/previous"
fi
ln -sfn "$release" "$base/current.new"
mv -T "$base/current.new" "$base/current"
systemctl restart "$unit"

ready=false
for _ in $(seq 1 60); do
  if curl -fsS -o /dev/null "$ready_url" 2>/dev/null; then
    ready=true
    break
  fi
  sleep 1
done

if [ "$ready" != true ]; then
  echo "$unit did not pass $ready_url within 60 seconds." >&2
  journalctl -u "$unit" -n 30 --no-pager >&2 || true
  if [ -n "$current_target" ] && [ -d "$current_target" ] && [ "$current_target" != "$(readlink -e "$release")" ]; then
    ln -sfn "$current_target" "$base/current.new"
    mv -T "$base/current.new" "$base/current"
    systemctl restart "$unit"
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

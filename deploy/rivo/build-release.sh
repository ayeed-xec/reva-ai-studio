#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out="${RELEASE_DIR:-$root/dist}"

if [ "$(uname -s)" != "Linux" ] || [ "$(uname -m)" != "x86_64" ]; then
  echo "Build on Ubuntu 24.04 x86_64, the platform rivo runs; this host is $(uname -s) $(uname -m)." >&2
  exit 1
fi

cd "$root"
version="${1:-$(git describe --tags --always --dirty)}"
if ! [[ "$version" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]]; then
  echo "The release version '$version' may only use letters, digits, '.', '_' and '-'." >&2
  exit 1
fi

cargo build --release --locked -p studio-server -p studio-backup
npm --prefix web ci
npm --prefix web run build

if find web/dist \( -iname '*prototype*' -o -iname 'REVA_AI_Lab_Portal*' -o -iname 'mockServiceWorker*' \) | grep -q .; then
  echo "web/dist holds prototype or mock files; release builds must not ship them." >&2
  exit 1
fi

name="reva-studio-$version"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

mkdir -p "$stage/$name/bin" "$stage/$name/deploy"
install -m 0755 target/release/studio-server target/release/studio-backup "$stage/$name/bin/"
cp -R web/dist "$stage/$name/web"
install -m 0755 deploy/rivo/install.sh deploy/rivo/postgres-setup.sh deploy/rivo/restore-rehearsal.sh "$stage/$name/deploy/"
install -m 0644 deploy/rivo/studio-server.service deploy/rivo/studio-pg.service \
  deploy/rivo/studio-backup.service deploy/rivo/studio-backup.timer deploy/rivo/studio.toml.example "$stage/$name/deploy/"
printf '%s\n' "$version" > "$stage/$name/VERSION"

mkdir -p "$out"
tar --sort=name --owner=0 --group=0 --numeric-owner -czf "$out/$name.tar.gz" -C "$stage" "$name"
echo "$out/$name.tar.gz"

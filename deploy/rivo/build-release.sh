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

cargo build --release --locked -p studio-server -p studio-backup -p labfeedback -p notices -p officehours
npm --prefix web ci
npm --prefix web run build

if [ -n "$(find web/dist \( -iname '*prototype*' -o -iname 'REVA_AI_Lab_Portal*' -o -iname 'mockServiceWorker*' \))" ]; then
  echo "web/dist holds prototype or mock files; release builds must not ship them." >&2
  exit 1
fi

name="reva-studio-$version"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

mkdir -p "$stage/$name/bin" "$stage/$name/deploy/extensions"
install -m 0755 target/release/studio-server target/release/studio-backup \
  target/release/labfeedback target/release/notices target/release/officehours "$stage/$name/bin/"
install -m 0644 deploy/rivo/extensions/*.service deploy/rivo/extensions/extension.env.example "$stage/$name/deploy/extensions/"
cp -R web/dist "$stage/$name/web"
python3 -m venv "$stage/lite"
"$stage/lite/bin/pip" install --quiet 'jupyterlite-core~=0.6.0' 'jupyterlite-pyodide-kernel~=0.6.0' 'jupyterlab~=4.4.10'
"$stage/lite/bin/pip" download --quiet --no-deps --only-binary=:all: -d "$stage/wheels" 'comm==0.2.3'
cp -R deploy/rivo/jupyterlite/reva-theme "$stage/reva-theme"
rm -rf "$stage/reva-theme/node_modules" "$stage/reva-theme/labextension"
npm --prefix "$stage/reva-theme" ci --no-audit --no-fund
(cd "$stage/reva-theme" && PATH="$stage/lite/bin:$PATH" jupyter labextension build .)
mkdir -p "$stage/lite-dir"
cp deploy/rivo/jupyterlite/overrides.json deploy/rivo/jupyterlite/jupyter-lite.json "$stage/lite-dir/"
(cd "$stage/lite-dir" && "$stage/lite/bin/jupyter" lite build --LiteBuildConfig.federated_extensions="$stage/reva-theme/labextension" --piplite-wheels "$stage/wheels/comm-0.2.3-py3-none-any.whl" --pyodide "https://github.com/pyodide/pyodide/releases/download/0.27.7/pyodide-0.27.7.tar.bz2" --output-dir "$stage/$name/jupyterlite")
rm -rf "$stage/lite" "$stage/wheels" "$stage/reva-theme" "$stage/lite-dir"
install -m 0755 deploy/rivo/install.sh deploy/rivo/postgres-setup.sh deploy/rivo/restore-rehearsal.sh deploy/rivo/smoke-test.sh "$stage/$name/deploy/"
install -m 0644 deploy/rivo/nginx/reva-studio.conf "$stage/$name/deploy/"
install -m 0644 deploy/rivo/studio-server.service deploy/rivo/studio-pg.service \
  deploy/rivo/studio-backup.service deploy/rivo/studio-backup.timer deploy/rivo/studio.toml.example deploy/rivo/studio.toml.live.example "$stage/$name/deploy/"
printf '%s\n' "$version" > "$stage/$name/VERSION"

mkdir -p "$out"
tar --sort=name --owner=0 --group=0 --numeric-owner -czf "$out/$name.tar.gz" -C "$stage" "$name"
echo "$out/$name.tar.gz"

# Deploying REVA AI Studio to rivo

This folder installs REVA AI Studio on the development host `rivo.race.reva.edu.in` without root. Everything runs as the deploy user under `$HOME/reva-studio`, as systemd user units.

rivo's nginx already proxies `/` on `https://rivo.race.reva.edu.in` to `127.0.0.1:8787`. `studio-server` listens there and serves the built web app itself, so no nginx change is needed. Taking over from the existing application means stopping that application's user unit so port 8787 is free; that is done by hand and is not part of this package.

| Part | Where |
|---|---|
| `studio-server` (web app, API, workers) | user unit `studio-server.service`, `127.0.0.1:8787`; metrics on `127.0.0.1:9464` |
| PostgreSQL | user unit `studio-pg.service`, `127.0.0.1:5432`, data in `$HOME/reva-studio/pgdata`, socket in `/tmp` (mode 0700) |
| Releases | `$HOME/reva-studio/releases/<version>`, with `current` and `previous` symlinks |
| Configuration and secrets | `$HOME/reva-studio/config/` (mode 0700): `studio.toml`, `database_url`, `db_password`, each mode 0600 |
| Data directory | `$HOME/reva-studio/data` |

`studio-server` applies its database migrations when it starts, so a release brings the schema with it. A failed migration shows as a failed `/readyz`, and `install.sh` then puts the previous release back.

## 1. Prerequisites

- SSH access as the deploy user, with systemd lingering enabled so user units keep running after logout. No sudo is used.
- A conda-style environment that provides `postgres`, `initdb`, `psql` and `pg_isready`. Pass its `bin` directory as `PG_BIN`.
- `curl` and `tar` on the host. No Node and no recent Rust are needed on the host: the tarball is built elsewhere.
- Outbound HTTPS to `gpu.reva.edu.in` and the identity provider (nothing connects inward from the cluster).

## 2. Get a release tarball

The `Release` workflow builds `reva-studio-<version>.tar.gz` on Ubuntu 24.04 for every tag `v*` and for manual runs (Actions, Release, Run workflow). Tag builds attach the tarball to the GitHub release; every build also keeps it as the workflow artifact `reva-studio-release`. To build by hand on an Ubuntu 24.04 x86_64 machine with Rust and Node 22:

```bash
deploy/rivo/build-release.sh v0.1.0
```

The result is `dist/reva-studio-v0.1.0.tar.gz`. Without an argument the version comes from `git describe`.

## 3. First install

Run on the host as the deploy user, with the tarball copied there.

Unpack the tarball somewhere temporary so the scripts can be run:

```bash
mkdir -p ~/reva-studio-upload && tar -xzf reva-studio-v0.1.0.tar.gz -C ~/reva-studio-upload
```

Create the database password (at least 16 characters from `A-Z a-z 0-9 . _ ~ -`):

```bash
install -d -m 0700 ~/reva-studio/config && (umask 0177; openssl rand -hex 24 > ~/reva-studio/config/db_password)
```

Initialise PostgreSQL, start `studio-pg`, and create the role and database `reva_studio`. It runs `initdb` only once, is safe to run again, and writes `config/database_url`. Replace the path with the environment's `bin` directory:

```bash
PG_BIN=/path/to/env/bin ~/reva-studio-upload/reva-studio-v0.1.0/deploy/postgres-setup.sh
```

Install the release. This unpacks it into `releases/`, writes `config/studio.toml` from the example if it is missing, installs and enables both user units, restarts them, and waits up to 60 seconds for `http://127.0.0.1:8787/readyz`:

```bash
~/reva-studio-upload/reva-studio-v0.1.0/deploy/install.sh reva-studio-v0.1.0.tar.gz
```

`config/studio.toml` holds only keys `studio-server` reads today, plus `server.web_dir`, which the host ignores until WP-16 adds it. Edit it when a later work package adds sections (identity, cluster, inference); `install.sh` never overwrites it.

If port 8787 is still held by the existing application, `studio-server` fails to bind and `install.sh` reports it. Stop the old unit by hand and run `systemctl --user restart studio-server.service`.

## 4. Later installs and rollback

Each install of a new tarball keeps the old release as `previous`, restarts the units and waits for `/readyz`. If `/readyz` does not pass within 60 seconds, `install.sh` restores the old `current` and exits with an error. It keeps the three newest releases plus `current` and `previous`.

```bash
~/reva-studio/current/deploy/install.sh reva-studio-v0.2.0.tar.gz
```

To go back to the previous release at any time:

```bash
~/reva-studio/current/deploy/install.sh --rollback
```

Rolling back again returns to the release you just left. Database migrations are not reversed; a release that needs a down migration is handled by hand.

Logs: `journalctl --user -u studio-server.service` and `journalctl --user -u studio-pg.service`.

## 5. Automatic deploys

`.github/workflows/release.yml` only builds and publishes the tarball. `.github/workflows/deploy-rivo.yml` is optional: on a tag `v*` it also builds the release, copies it and `install.sh` over SSH and runs `install.sh`. It uses the four repository secrets below, which the owner adds; no value is in the repository. Without the secrets the workflow stops at its first step with a clear error. The usual route is to download the tarball and run `install.sh` over SSH by hand.

The pull request check `Deploy files` runs `shellcheck` on the scripts and `nginx -t` on the reference site, both in containers.

## 6. What the operator provides

| Item | Detail |
|---|---|
| SSH access | A deploy user with lingering enabled and no sudo. For `deploy-rivo.yml`, rivo must also be reachable from GitHub-hosted runners; if it is only on the campus network or VPN, use a self-hosted runner or deploy by hand. |
| Four repository secrets (only for `deploy-rivo.yml`) | `RIVO_SSH_HOST`, `RIVO_SSH_USER`, `RIVO_SSH_KEY` (private key of a key pair made for this purpose), `RIVO_SSH_KNOWN_HOSTS` (the host's line from `ssh-keyscan`, checked against the fingerprint IT gives). |
| `PG_BIN` | The `bin` directory of the environment that provides PostgreSQL. |
| Microsoft Entra redirect URI | Register `https://rivo.race.reva.edu.in/api/auth/oidc/callback` as a web redirect URI. The path is `CALLBACK_PATH` in `crates/studio-auth/src/oidc/mod.rs`; the host part comes from the public URL, which must be `https://rivo.race.reva.edu.in`. |
| Retiring the old application | Done by hand; no script here stops or removes it. |

## 7. Reference nginx site

`nginx/reva-studio.conf` is not used on rivo. It is a reference for a future host where root is available and nginx can be reloaded: HTTP redirects to HTTPS and `/` is proxied to `127.0.0.1:8787` with upgrade headers, `proxy_buffering off` and 3600 s timeouts. The certificate lines are `__SSL_` placeholders to fill in from that host. CI checks that it passes `nginx -t`. Nothing in this package enables or disables an nginx site.

## 8. Left out on purpose

- Backups and restore (WP-53) and the fresh-host walk-through for R4 (WP-52).
- JupyterHub, which has its own folder `deploy/rivo/jupyterhub/`.
- Sandboxing options that need user namespaces (`ProtectSystem`, `PrivateTmp`); the units keep `NoNewPrivileges`, `UMask=0077` and the seccomp-based restrictions.
- TLS certificates and nginx changes on rivo.

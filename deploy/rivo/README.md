# Deploying REVA AI Studio without root

This folder installs REVA AI Studio on a shared host as the deploy user, with no root. Everything lives under `~/reva-studio` and runs as systemd user units.

| Part | Where |
|---|---|
| `studio-server` (web app, API, workers) | user unit `studio-server.service`; API on `127.0.0.1:8787`, metrics on `127.0.0.1:9464` |
| PostgreSQL | user unit `studio-pg.service`, `127.0.0.1:5432`, data in `~/reva-studio/pgdata` |
| Releases | `~/reva-studio/releases/<version>`, with `current` and `previous` symlinks |
| Configuration | `~/reva-studio/config/studio.toml` (mode 600), plus `database_url` written by `postgres-setup.sh` |
| Secrets | files under `~/reva-studio/secrets/` (directory mode 700, files mode 600), referenced from `studio.toml` by `token_file`, `password_file` and similar keys |
| Data | `~/reva-studio/data` |

Secrets never go in the repository, in `studio.toml` itself, or in a command line. `studio-server` refuses a secret file that every user on the host can read.

## 1. Prerequisites

- SSH access as the deploy user, with systemd lingering enabled so user units keep running after logout.
- An environment that provides `postgres`, `initdb`, `psql` and `pg_isready`; pass its `bin` directory as `PG_BIN`.
- `curl` and `tar` on the host. Node and Rust are not needed there: the tarball is built elsewhere.
- Outbound HTTPS to the cluster and the identity provider.

## 2. Get a release tarball

The `Release` workflow builds `reva-studio-<version>.tar.gz` for every tag `v*` and attaches it to the GitHub release. To build by hand on Ubuntu 24.04 x86_64 with Rust and Node 22:

```bash
deploy/rivo/build-release.sh v0.1.0
```

The result is `dist/reva-studio-v0.1.0.tar.gz`.

## 3. First install

Copy the tarball to the host and unpack it somewhere temporary so the scripts can run:

```bash
mkdir -p ~/reva-studio-upload && tar -xzf reva-studio-v0.1.0.tar.gz -C ~/reva-studio-upload
```

Create the database password (at least 16 characters from `A-Z a-z 0-9 . _ ~ -`), then initialise PostgreSQL and the `reva_studio` role and database. The setup script is safe to run again:

```bash
install -d -m 0700 ~/reva-studio/config && (umask 0177; openssl rand -hex 24 > ~/reva-studio/config/db_password)
PG_BIN=/path/to/env/bin ~/reva-studio-upload/reva-studio-v0.1.0/deploy/postgres-setup.sh
```

Create the secrets directory and put each secret in its own file:

```bash
install -d -m 0700 ~/reva-studio/secrets
```

Install the release. `install.sh` unpacks it into `releases/`, writes `config/studio.toml` from the example if it is missing, checks the config, installs and enables both user units, and waits up to 60 seconds for `/readyz`:

```bash
~/reva-studio-upload/reva-studio-v0.1.0/deploy/install.sh reva-studio-v0.1.0.tar.gz
```

`install.sh` never overwrites an existing `studio.toml`. Edit it to add sections such as identity, metrics and plugins, then check it.

## 4. Check the config before you install

The new binary can validate a config without touching the database:

```bash
~/reva-studio/current/bin/studio-server --check-config ~/reva-studio/config/studio.toml
```

It loads `studio.toml` exactly as startup does, builds the adapters and plugins the file enables, and confirms every referenced secret file exists, is readable and is not world-readable. It never connects to PostgreSQL and never runs migrations. It prints `config OK` and exits 0, or prints the same error startup would give and exits non-zero.

`install.sh` runs this check with the new release's binary before it restarts anything or migrates. If the check fails, the install stops with a message and the running release, its units and the database are left untouched. Fix the config and run `install.sh` again.

## 5. Later installs

```bash
~/reva-studio/current/deploy/install.sh reva-studio-v0.2.0.tar.gz
```

The old release becomes `previous`, the units restart, and `install.sh` waits for `/readyz`. If `/readyz` does not pass within 60 seconds, it puts the old `current` back and exits with an error. It keeps the three newest releases plus `current` and `previous`.

## 6. Check that it is running

```bash
curl -fsS http://127.0.0.1:8787/readyz
systemctl --user status studio-server.service studio-pg.service
journalctl --user -u studio-server.service -n 50 --no-pager
```

`/readyz` answers 200 only when the server can reach its database and has finished starting.

## 7. Rollback

Rollback is binary-only. It works only when the new release added no database migrations.

```bash
~/reva-studio/current/deploy/install.sh --rollback
```

This points `current` back at `previous` and restarts `studio-server`. Rolling back again returns to the release you just left.

Migrations are applied forward when a release starts, and they are never reversed. Once a new release has migrated the database, an older binary refuses to run against it. In that case do not roll back: roll forward with a fixed release, or restore the database from a backup. See [docs/RUNBOOK.md](../../docs/RUNBOOK.md).

## 8. Deploys from GitHub

`.github/workflows/deploy-rivo.yml` can build a tag and install it over SSH, but it only runs when the four repository secrets `RIVO_SSH_HOST`, `RIVO_SSH_USER`, `RIVO_SSH_KEY` and `RIVO_SSH_KNOWN_HOSTS` are set. Without them the job is skipped and the workflow stays green. Deploys to the live host are manual for now: download the tarball and run `install.sh` as above.

The pull request check `Deploy files` runs `shellcheck` on the scripts and `nginx -t` on the reference site.

## 9. Reference nginx site

`nginx/reva-studio.conf` is a reference for a host where root is available: HTTP redirects to HTTPS and `/` is proxied to `127.0.0.1:8787`. The certificate lines are `__SSL_` placeholders. Nothing in this folder enables or disables an nginx site.

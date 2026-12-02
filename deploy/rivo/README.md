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

## Fresh host

Follow these steps in order on a host where REVA AI Studio has never been installed. You need an account on the host (the deploy user, not root) and about 30 minutes. Replace `v0.1.0` with the release you were given.

1. Ask the host administrator, once, to turn on lingering so the services keep running after you log out. The installer checks this and stops with the exact command if it is off:

   ```bash
   sudo loginctl enable-linger <deploy-user>
   ```

2. Check the host has `curl`, `tar` and `openssl`, and find the directory that holds `postgres`, `initdb`, `psql` and `pg_isready`. Call that directory `PG_BIN`. For example, a conda environment with the `postgresql` package has them in its `bin` directory.

3. Copy `reva-studio-v0.1.0.tar.gz` to the host, then unpack the release somewhere temporary so its scripts can run:

   ```bash
   mkdir -p ~/reva-studio-upload && tar -xzf reva-studio-v0.1.0.tar.gz -C ~/reva-studio-upload
   ```

4. Run the installer. On a fresh host it creates `~/reva-studio` and its folders, creates the database password, sets up PostgreSQL, installs and starts the user services, writes `~/reva-studio/config/studio.toml` from the example, and checks that file:

   ```bash
   PG_BIN=/path/to/env/bin ~/reva-studio-upload/reva-studio-v0.1.0/deploy/install.sh reva-studio-v0.1.0.tar.gz
   ```

5. The first run normally stops at the config check, because the example names a cluster token and an image registry that are yours to supply. Put each secret in its own file with mode 600 (the check tells you which one is missing), edit `~/reva-studio/config/studio.toml` to your values, then run the same command again. Every step before the check is skipped when already done, so running it again is always safe.

6. When the installer prints `REVA AI Studio v0.1.0 is running`, the server has passed `/readyz`. Run the smoke test:

   ```bash
   bash ~/reva-studio-upload/reva-studio-v0.1.0/deploy/smoke-test.sh
   ```

   It checks `/readyz`, the web app, the security headers and that the account and chat routes under `/api/` refuse a request without a sign-in (the chat plugin must be enabled in `studio.toml`). To also check that chat streams, put a test account in a file you keep outside any repository (the user name on the first line, the password on the second, mode 600) and pass it in:

   ```bash
   SMOKE_ACCOUNT_FILE=$HOME/smoke-account bash ~/reva-studio-upload/reva-studio-v0.1.0/deploy/smoke-test.sh
   ```

   The test account must use local sign-in. To test through the public address, pass it as the first argument, for example `bash ~/reva-studio-upload/reva-studio-v0.1.0/deploy/smoke-test.sh https://studio.example.org`; the header check then also covers what nginx adds.

7. Put the nginx site in front (section 9) when you want people to reach it by name.

Run the installer again at any time with the same tarball: when nothing has changed it changes nothing. If a step fails, the message says what to fix; fix it and run the same command again.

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

`install.sh` runs the database setup below itself on a host that has no `config/database_url`, so on a fresh host you can skip to the install command (see "Fresh host"). To set the database up by hand, or to choose your own password (at least 16 characters from `A-Z a-z 0-9 . _ ~ -`), initialise PostgreSQL and the `reva_studio` role and database. The setup script is safe to run again:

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

The pull request check `Deploy files` runs `shellcheck` on the scripts (including `smoke-test.sh`) and `nginx -t` on the reference site.

## 9. Reference nginx site

`nginx/reva-studio.conf` (in the release as `deploy/reva-studio.conf`) is a reference for a host where root is available: HTTP redirects to HTTPS and `/` is proxied to `127.0.0.1:8787`. The certificate lines are `__SSL_` placeholders. Nothing in this folder enables or disables an nginx site.

The site also:

- sends `Strict-Transport-Security` for a year;
- limits sign-in to 10 requests a minute per address (burst of 5) on `/api/auth/local/sign-in` and the two OIDC sign-in paths, and answers a plain "Too many sign-in attempts" text with status 429 beyond that;
- sends `/api/chat/completions` unbuffered with a 5 minute read timeout so answers appear as they are written, and every other route with a 60 second timeout;
- serves `/jupyter/` and removes the Studio session cookie from the request before it reaches JupyterHub, so a student's notebook server never receives it. This is an interim measure (finding H1 in `docs/SECURITY_REVIEW.md`) until notebooks have their own host name. Do not also include the `/etc/nginx/snippets/reva-jupyter.conf` snippet that `jupyterhub/install.sh` writes, because it would define `/jupyter/` a second time without the cookie removal.

`smoke-test.sh` run against the HTTPS address confirms the headers nginx adds.

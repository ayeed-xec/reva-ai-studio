# Deploying REVA AI Studio to rivo

This folder installs REVA AI Studio on the development host `rivo.race.reva.edu.in` next to the application that is served there today. Installing does not change what visitors see. Switching nginx to the new site is a separate, manual step that needs approval (section 3).

What runs on the host after install:

| Part | Where |
|---|---|
| `studio-server` (API, workers, metrics) | systemd unit `studio-server.service`, listens on `127.0.0.1:8080`, metrics on `127.0.0.1:9464` |
| React app | static files in `/opt/reva-studio/current/web`, served by nginx |
| PostgreSQL | Ubuntu package, database and role `reva_studio` on `127.0.0.1` |
| Release files | `/opt/reva-studio/releases/<version>`, `current` and `previous` symlinks |
| Configuration | `/etc/reva-studio/studio.toml` and secret files next to it |
| Data directory | `/var/lib/reva-studio`, owned by the `reva-studio` user |

`studio-server` applies its database migrations when it starts, so a release brings the schema with it and no separate migration step exists. A failed migration shows as a failed `/readyz`, and `install.sh` then puts the previous release back.

## 1. Prerequisites

- Ubuntu 24.04 x86_64 with nginx 1.24 already serving `https://rivo.race.reva.edu.in`.
- A person with root access, or an SSH user with passwordless `sudo`, for the install steps.
- Outbound HTTPS from the host to `gpu.reva.edu.in` and the identity provider (no inbound connection from the cluster).
- Release tarball: built by the `Deploy to rivo` workflow on a `v*` tag, or on any Ubuntu 24.04 x86_64 machine with Rust, Node 22 and Git:

```bash
deploy/rivo/build-release.sh v0.1.0
```

The result is `dist/reva-studio-v0.1.0.tar.gz`. Without an argument the version comes from `git describe`.

## 2. First install

Run these on the host as root. Copy the tarball to the host first.

Create the configuration directory and the database password. The password needs at least 16 characters from `A-Z a-z 0-9 . _ ~ -`.

```bash
install -d -m 0755 /etc/reva-studio
```

```bash
(umask 0177; openssl rand -hex 24 > /etc/reva-studio/db_password)
```

Install PostgreSQL if needed and create the role and database. The script is safe to run again; it also rewrites `/etc/reva-studio/database_url` with the connection URL and checks that the role can log in.

```bash
tar -xzOf reva-studio-v0.1.0.tar.gz reva-studio-v0.1.0/deploy/postgres-setup.sh | bash
```

Write `studio.toml` from the example inside the tarball and adjust it. The keys are the ones `studio-server` reads; nothing else belongs in this file yet.

```bash
tar -xzOf reva-studio-v0.1.0.tar.gz reva-studio-v0.1.0/deploy/studio.toml.example > /etc/reva-studio/studio.toml
```

Install the release. This creates the `reva-studio` user, unpacks the release, installs and enables the unit, starts it and waits up to 60 seconds for `http://127.0.0.1:8080/readyz`.

```bash
tar -xzOf reva-studio-v0.1.0.tar.gz reva-studio-v0.1.0/deploy/install.sh | bash -s -- "$PWD/reva-studio-v0.1.0.tar.gz"
```

`install.sh` does not touch nginx. Visitors still see the old application.

Secrets live in files in `/etc/reva-studio/`, mode 0600, owned by `reva-studio`. `install.sh` sets that on every file there except `studio.toml`, `db_password` and `nginx-previous-site`. Keep `db_password` at mode 0600 owned by root; the service never reads it.

### Later installs and rollback of the application

Every `v*` tag runs the same install. By hand:

```bash
sudo bash install.sh reva-studio-v0.2.0.tar.gz
```

`install.sh` keeps the three newest releases plus `current` and `previous`. If the new release does not pass `/readyz` within 60 seconds, the script restores the old `current` and exits with an error. To go back to an earlier release later:

```bash
sudo /opt/reva-studio/current/deploy/install.sh --release v0.1.0
```

## 3. Cut-over to REVA AI Studio

Do this only after approval. It replaces the existing nginx site for `rivo.race.reva.edu.in` with `reva-studio.conf`.

1. Confirm `systemctl is-active studio-server` and `curl -fsS http://127.0.0.1:8080/readyz` succeed.
2. Copy the site file and set the certificate paths. Take both paths from the existing site's `ssl_certificate` and `ssl_certificate_key` lines, and copy over any other TLS lines it carries (for example a certbot options include or `ssl_dhparam`). If certificate renewal answers HTTP-01 challenges from a webroot on port 80, copy that `location` into the port 80 block as well.

```bash
install -m 0644 /opt/reva-studio/current/deploy/nginx/reva-studio.conf /etc/nginx/sites-available/reva-studio.conf
```

```bash
editor /etc/nginx/sites-available/reva-studio.conf
```

3. Run the switch. It finds the enabled site whose `server_name` is `rivo.race.reva.edu.in`; if it cannot pick one, pass the name of the link in `sites-enabled`.

```bash
sudo /opt/reva-studio/current/deploy/switch-nginx.sh
```

The script refuses to run while a `__SSL_` placeholder is left in the site file or `/readyz` is failing. It removes only the old site's link in `/etc/nginx/sites-enabled` (the old file stays in `sites-available`), links `reva-studio.conf`, runs `nginx -t`, reloads nginx and requests `https://rivo.race.reva.edu.in/` locally. If any of those fail it puts the old link back. It records the old link in `/etc/reva-studio/nginx-previous-site`.

4. Open `https://rivo.race.reva.edu.in/` in a browser and sign in.

### Rolling the cut-over back

```bash
sudo /opt/reva-studio/current/deploy/rollback-nginx.sh
```

This is the exact reverse: it removes the `reva-studio.conf` link, restores the recorded link to the old site, runs `nginx -t` and reloads nginx. If `nginx -t` rejects the old site, it re-links the new site and stops. `studio-server` keeps running and can be stopped separately with `systemctl stop studio-server`.

## 4. Automatic deploys

`.github/workflows/deploy-rivo.yml` runs only when a tag matching `v*` is pushed. It builds the release, copies the tarball and `install.sh` to the host over SSH and runs `install.sh` with `sudo`. It never runs `switch-nginx.sh`, so a tag cannot change what visitors see.

The pull request check `Deploy files` runs `shellcheck` on the scripts and `nginx -t` against the site on nginx 1.24, both in containers.

## 5. What the operator provides

| Item | Detail |
|---|---|
| SSH access for the workflow | A user on rivo with passwordless `sudo`, reachable from GitHub-hosted runners. If rivo is only reachable on the campus network or VPN, a self-hosted runner on that network is needed instead, and the workflow's `runs-on` changes. |
| Four repository secrets | `RIVO_SSH_HOST` (host name), `RIVO_SSH_USER` (login), `RIVO_SSH_KEY` (private key of a key pair made for this purpose), `RIVO_SSH_KNOWN_HOSTS` (the host's line from `ssh-keyscan`, checked against the fingerprint IT gives). Add them under Settings, Secrets and variables, Actions. The workflow stops with a clear error if one is empty. |
| Microsoft Entra redirect URI | Register `https://rivo.race.reva.edu.in/api/auth/oidc/callback` as a web redirect URI on the application. The path is `CALLBACK_PATH` in `crates/studio-auth/src/oidc/mod.rs`; the host part comes from the public URL, which must be `https://rivo.race.reva.edu.in`. |
| Certificate paths | From the existing nginx site, as described in section 3. |
| Sign-in and cluster settings | The identity, cluster and inference sections of `studio.toml` and their secret files are added with the work that reads them; this package ships only what `config.rs` reads today. |

## 6. Left out on purpose

- Backups and restore (WP-53), and the fresh-host walk-through that reaches `/readyz` from this README alone (WP-52, R4).
- JupyterHub, which has its own folder `deploy/rivo/jupyterhub/`.
- Obtaining or renewing TLS certificates. The certificate stays with the existing site setup.
- Enabling the nginx site or disabling the old one from any automated path.

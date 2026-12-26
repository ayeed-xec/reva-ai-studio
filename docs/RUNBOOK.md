# REVA AI Studio: operations runbook

This runbook covers the old single-host install. The live studio runs in the cluster: to deploy a release there, follow [`DEPLOY.md`](DEPLOY.md).

For the person who keeps REVA AI Studio running on the host. It assumes the layout that `deploy/rivo/install.sh` creates: everything under `$HOME/reva-studio`, run as the deploy user, with these systemd user services.

| Service | What it is |
|---|---|
| `studio-server.service` | The web app, the API and the background workers, on `127.0.0.1:8787` |
| `studio-pg.service` | PostgreSQL, on `127.0.0.1:5432` |
| `studio-backup.timer` | Starts `studio-backup.service` every night at 02:30 |

JupyterHub is a system service, `reva-jupyterhub`, installed by `deploy/rivo/jupyterhub/install.sh` and managed with `sudo`.

All `systemctl --user` and `journalctl --user` commands below are run as the deploy user. If they say "Failed to connect to bus", run `export XDG_RUNTIME_DIR=/run/user/$(id -u)` first.

## 1. First look

Run these three commands whenever someone reports a problem. They tell you which section below applies.

```bash
systemctl --user status studio-server.service studio-pg.service --no-pager
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8787/readyz
journalctl --user -u studio-server.service -n 50 --no-pager
```

`/readyz` answers 200 when `studio-server` can reach its database and 503 when it cannot. `/healthz` answers 200 whenever the process is running. The other problems in this runbook do not turn `/readyz` red: the server keeps running and shows a plain message to users, and the details are in the log.

Everything the server writes to the log is JSON. To read only warnings and errors:

```bash
journalctl --user -u studio-server.service -n 200 --no-pager | grep -E '"level":"(WARN|ERROR)"'
```

## 2. When something is down

Each entry says what people see, how to confirm, and what to do. Nothing here loses data on its own: bookings and queued grading are kept in the database and continue when the dependency returns.

### 2.1 The model router is down

**People see:** chat and the model gateway show a message that the model service is not available. Labs, grades, bookings and notebooks that do not call a model keep working. Lab pages can still be opened and read.

**Check:**

```bash
curl -sS -m 10 -o /dev/null -w '%{http_code}\n' https://aistudio.reva.edu.in/api/gateway/v1/models
journalctl --user -u studio-server.service -n 100 --no-pager | grep -i -E 'router|gateway|inference'
```

A 200 means the router is up and the problem is on our side (go to section 1). A timeout, a connection error or a 5xx means the router or the network path to it is down.

**Action:** the router belongs to MiPhi. Tell them it is down and quote the status code. Nothing needs restarting on this host. If the status is 401 or 403, the router key has been rotated or revoked; ask MiPhi for a new key and save it on **Administration, Connections** (section 11.2); it is used at once, with no restart. A key kept only in the secret file named in `studio.toml` (mode 0600) is read when the service starts, so after changing that file run `systemctl --user restart studio-server.service`.

### 2.2 Prometheus is down, or its token has expired

**People see:** the admin monitoring page shows GPU figures as unavailable or out of date. Booking and teaching are not affected.

**Check:** the address and token file are in the `[metrics]` section of `~/reva-studio/config/studio.toml`.

```bash
grep -A3 '^\[metrics\]' ~/reva-studio/config/studio.toml
curl -sS -m 10 -o /dev/null -w '%{http_code}\n' -H "Authorization: Bearer $(cat TOKEN_FILE)" "ENDPOINT/api/v1/query?query=up"
```

Replace `TOKEN_FILE` and `ENDPOINT` with the two values from the file. 200 means Prometheus answers. 401 or 403 means the token expired. A timeout or 5xx means Prometheus is down.

**Action:** for an expired token, ask MiPhi for a new one and save it on **Administration, Connections, Prometheus** (section 11.2); it is used at once. If the token is kept only in the token file, write it there (mode 0600) and run `systemctl --user restart studio-server.service`. If Prometheus is down, ask MiPhi to restart it. Alerts that depend on it stay quiet until it returns, so check the cluster by other means meanwhile.

### 2.3 JupyterHub is down

**People see:** "Open notebook" says notebooks are unavailable. Submissions already received stay saved. Grading of notebooks waits in the queue and starts when the hub is back.

**Check:**

```bash
sudo systemctl status reva-jupyterhub --no-pager
curl -sS -m 10 -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8081/jupyter/hub/api/
sudo journalctl -u reva-jupyterhub -n 100 --no-pager
docker ps --format '{{.Names}}' | head
```

**Action:** `sudo systemctl restart reva-jupyterhub`, then repeat the curl until it answers 200. If Docker is not running, `sudo systemctl start docker` first. Students' running notebooks are stopped by a hub restart; they can open a new one, and their files are kept. If the hub fails to start, read the journal lines above; the usual causes are a full disk (section 2.5) and a missing service token file.

### 2.4 PostgreSQL is down

**People see:** pages fail to load data and sign-in fails. `/readyz` answers 503. Nothing is lost: nothing can be written while the database is down.

**Check:**

```bash
systemctl --user status studio-pg.service --no-pager
journalctl --user -u studio-pg.service -n 100 --no-pager
curl -s http://127.0.0.1:8787/readyz
df -h ~
```

**Action:** `systemctl --user restart studio-pg.service`, then `systemctl --user restart studio-server.service`. PostgreSQL recovers by itself after a crash; the start can take a minute. If the log says "No space left on device", free space first (section 2.5). If it says the data directory is corrupt or missing, do not delete anything: restore from the latest backup (section 4) into a new data directory and ask for help before overwriting `~/reva-studio/pgdata`.

### 2.5 The disk is full

**People see:** uploads and submissions fail, pages become slow or fail, and PostgreSQL may stop (section 2.4). The log says "No space left on device".

**Check:**

```bash
df -h ~
du -sh ~/reva-studio/* 2>/dev/null | sort -h
journalctl --user --disk-usage
```

**Action:** free space in this order, checking `df -h ~` after each step.

1. Old backups beyond what you need: `ls -lh ~/reva-studio/backups`, then remove the oldest files by hand. The nightly job keeps 14.
2. Old releases: `ls ~/reva-studio/releases`. Never remove the ones `current` and `previous` point to (`readlink ~/reva-studio/current ~/reva-studio/previous`).
3. Logs: `journalctl --user --vacuum-size=200M`.
4. Rehearsal leftovers: `ls -d ~/reva-studio/rehearsal.*` and remove them, and drop any `reva_studio_rehearsal_*` database (section 5).

Then start whatever stopped (`systemctl --user restart studio-pg.service studio-server.service`). If space keeps running out, copy the backups to another machine and ask IT for more disk. Do not delete files from `pgdata` or from the blob directory.

### 2.6 The file store is missing

The file store is the directory named by `root` in the `[blobs]` section of `studio.toml`. It holds lab bundles, submissions and executed notebooks.

**People see:** lab pages open but "Download lab" and "Submit your work" fail; graders cannot open submissions. Pages that do not use files work.

**Check:**

```bash
grep -A3 '^\[blobs\]' ~/reva-studio/config/studio.toml
ls -ld BLOB_ROOT
ls BLOB_ROOT | head
df -h BLOB_ROOT
```

Replace `BLOB_ROOT` with the `root` value.

**Action:** if the directory is there but empty, or the path is on a disk that is not mounted, the disk is the problem: remount it or ask IT, and do not restore over it. If the directory was deleted, take the files from the newest archive:

```bash
mkdir -p ~/reva-studio/blobs-recovered
tar -xf ~/reva-studio/backups/studio-backup-YYYYMMDDTHHMMSSZ.tar -C ~/reva-studio/blobs-recovered blobs
mkdir -p BLOB_ROOT && cp -a ~/reva-studio/blobs-recovered/blobs/. BLOB_ROOT/
```

Files uploaded since that night are not in the archive. The database still lists them, so tell the people affected to upload again.

## 3. Backup

`studio-backup` makes one archive per run. The archive is a single `.tar` file named `studio-backup-YYYYMMDDTHHMMSSZ.tar` and holds:

- `database.dump`: the whole database, taken with `pg_dump` in a single consistent snapshot while the service keeps running.
- `blobs/`: every file in the file store.
- `config/studio.toml`: the configuration file.
- `secrets/`: every file in the secrets directory (`~/reva-studio/secrets`, including `extensions/`), kept at mode 0600.
- `manifest.json`: the time, the database migration version, the row count of every table, and a SHA-256 checksum of every file.

It reads the database address and the file store location from the same `studio.toml` that `studio-server` uses, and the nightly unit points it at the secrets directory with `--secrets`. The archive is written at mode 0600 and stays on the same host, so it holds every password and token: keep `~/reva-studio/backups` at mode 0700 and treat any copy you make as secret as the secrets directory itself. `pg_dump` must be on the `PATH`; the service unit adds `~/reva-studio/pg-bin`.

### 3.1 Install the nightly timer

Run once as the deploy user, from the installed release:

```bash
install -m 0644 ~/reva-studio/current/deploy/studio-backup.service ~/reva-studio/current/deploy/studio-backup.timer ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now studio-backup.timer
systemctl --user list-timers studio-backup.timer
```

The timer runs at 02:30 every night. `Persistent=true` means that if the host was off at 02:30, the backup runs as soon as it is back. The job keeps the 14 newest archives in `~/reva-studio/backups` and deletes older ones. The unit files are copied only by this step, so repeat it after an upgrade that changes them.

### 3.2 Run a backup now, and check the last one

Take one before every install or upgrade (section 6):

```bash
systemctl --user start studio-backup.service
journalctl --user -u studio-backup.service -n 5 --no-pager
ls -lh ~/reva-studio/backups
```

The last line the service logs is the path of the new archive. A failed run shows `studio-backup:` followed by what went wrong, for example that `pg_dump` is not on the `PATH`. Check the nightly job each week:

```bash
systemctl --user status studio-backup.service --no-pager
```

### 3.3 Keep a copy somewhere else

The archives sit on the same machine as the data they protect. Copy them to another machine regularly (for example `rsync -a ~/reva-studio/backups/ backup-host:/path/`). Without an off-host copy, a lost disk loses both.

## 4. Restore

A restore always goes into a new, empty database and an empty directory. `studio-backup` refuses to restore into a database that has tables or a directory that has files, so it cannot overwrite live data by mistake.

### 4.1 Restore into a new database

Create an empty database (the role and password are those in `~/reva-studio/config/database_url`):

```bash
psql -h /tmp -p 5432 -d postgres -c 'CREATE DATABASE reva_studio_restored OWNER reva_studio'
```

Restore into it, using the same URL as `database_url` with the new database name at the end:

```bash
~/reva-studio/current/bin/studio-backup restore \
  --archive ~/reva-studio/backups/studio-backup-YYYYMMDDTHHMMSSZ.tar \
  --database-url "$(sed 's#/[^/]*$#/reva_studio_restored#' ~/reva-studio/config/database_url)" \
  --blobs ~/reva-studio/restored-blobs \
  --config-dir ~/reva-studio/restored-config \
  --secrets-dir ~/reva-studio/restored-secrets
```

The two extra directories must be new or empty too. They receive `studio.toml` and the secret files at mode 0600. Leave them out only for an archive made before these were backed up, which holds the database and file store alone.

The command first checks that the file checksums in the archive match the manifest, then loads the database, then counts every table and compares with the manifest. It prints one line on success and exits with a non-zero status and a plain message on any mismatch (a table with a different row count, a file with a different checksum, a missing or extra file, a different migration version). Do not use a restore that reported a mismatch.

### 4.2 Make the restored copy the live system

Only do this when the live database is lost or damaged, and after saving whatever is left of it.

1. Stop the server: `systemctl --user stop studio-server.service`.
2. Move the damaged data aside rather than deleting it: rename the old database (`ALTER DATABASE reva_studio RENAME TO reva_studio_damaged`, run through `psql -h /tmp -d postgres` after closing connections) and the old blob directory (`mv BLOB_ROOT BLOB_ROOT.damaged`).
3. Rename the restored database to `reva_studio` and move `~/reva-studio/restored-blobs` to `BLOB_ROOT`. If `studio.toml` or the secrets were lost too, copy them from `~/reva-studio/restored-config` and `~/reva-studio/restored-secrets` back into `~/reva-studio/config` and `~/reva-studio/secrets`.
4. Start the server: `systemctl --user start studio-server.service`, then check `/readyz` and sign in.

Anything written after the archive was made is not in it. Tell people the time of the archive.

## 5. Restore rehearsal

A backup is only useful if it restores. `restore-rehearsal.sh` proves it without touching live data. Run it after the first backup, then once a month and after any upgrade:

```bash
PATH=~/reva-studio/pg-bin:$PATH ~/reva-studio/current/deploy/restore-rehearsal.sh
```

It does the following, in order:

1. Takes the newest archive in `~/reva-studio/backups`.
2. Creates a scratch database `reva_studio_rehearsal_<time>` on the same PostgreSQL and restores the archive into it and into a scratch directory under `~/reva-studio`.
3. Starts a second `studio-server` on `127.0.0.1:18787` (metrics on 19464) against the scratch copy. Its configuration is the live `studio.toml` with the ports, database and file store changed and the `[notifications]` section removed, so the rehearsal cannot send mail or Teams messages to real people.
4. Waits up to 60 seconds for `/readyz` on the second server to answer 200.
5. Compares the row counts of the scratch database with the manifest.
6. Stops the second server, drops the scratch database and deletes the scratch directory, whether or not the rehearsal passed.

It ends with "Restore rehearsal passed" and exit status 0, or "Restore rehearsal FAILED" and a non-zero status with the reason above it. Set `REHEARSAL_PORT` and `REHEARSAL_METRICS_PORT` if those ports are taken. If the script was interrupted and left a scratch database behind, remove it with `psql -h /tmp -d postgres -c 'DROP DATABASE reva_studio_rehearsal_TIME WITH (FORCE)'`.

The rehearsal needs room for a second copy of the database and file store; check `df -h ~` first.

## 6. Releases and rollback

Take a backup before every install, so the data from before the upgrade can be brought back:

```bash
systemctl --user start studio-backup.service
~/reva-studio/current/deploy/install.sh reva-studio-VERSION.tar.gz
```

`install.sh` starts the new release, waits for `/readyz`, and puts the old release back by itself if the new one does not become ready within 60 seconds. `install.sh --rollback` switches back to the previous release at any time.

Rolling back the program is not always enough, because `studio-server` applies its database migrations when it starts. Decide like this:

| Did the new release add migrations? | What to do |
|---|---|
| No | `~/reva-studio/current/deploy/install.sh --rollback`. This is safe: the old program runs on the unchanged database. |
| Yes | Do not roll the program back on its own: the old program does not know the new tables or columns and may fail or write wrong data. Either roll forward (install a fixed release), or restore the backup taken before the upgrade (section 4) and run the old release against the restored copy. Restoring loses what was entered since the upgrade. |

To tell whether a release added migrations, compare the migration version in the pre-upgrade archive's `manifest.json` (`tar -xOf ARCHIVE manifest.json | grep migration_version`) with the new release: if the release notes list a new migration, or the number differs after the upgrade, it did.

### 6.1 Upgrade from v0.4.0 to v1.0.0-rc.1

v0.4.0 ends at migration 0033. rc.1 applies 0034 to 0049 when it starts, all in one go. 0045 to 0049 come from the last pull requests before rc.1: researchers' models, usage budgets, aiDAPTIV runs, console uploads and dataset copies. [CHANGELOG.md](../CHANGELOG.md) says what each migration does. Only 0046 takes time in proportion to the data: it rewrites every row of `gateway_usage` and builds `gateway_usage_daily` from it. No migration drops data, but v0.4.0 cannot run on the result, so the backup in step 1 is the way back.

Do the steps in this order, as the deploy user on rivo.

1. **Backup first.** Take a backup and check it before touching anything else:

   ```bash
   systemctl --user start studio-backup.service
   journalctl --user -u studio-backup.service -n 5 --no-pager
   tar -xOf "$(ls -t ~/reva-studio/backups/*.tar | head -1)" manifest.json | grep migration_version
   ```

   The version must be 33. Write down the archive name: step 9 restores it. Copy it off the host (section 3.3) and run the restore rehearsal (section 5) on it. Do not start an upgrade from a backup that has not been shown to restore.
2. **Size of the usage table.** `psql "$(cat ~/reva-studio/config/database_url)" -c 'SELECT count(*) FROM gateway_usage'`. Under a few million rows 0046 takes seconds. Above that, upgrade outside class hours: the studio is not ready until every migration has run, and `install.sh` puts v0.4.0 back by itself if `/readyz` does not answer within 60 seconds (step 9 then applies).
3. **The new `studio.toml`.** Unpack the rc.1 tarball somewhere apart (`mkdir ~/rc1 && tar -xzf reva-studio-v1.0.0-rc.1.tar.gz -C ~/rc1 --strip-components=1`). Start from `~/rc1/deploy/studio.toml.live.example` (in the repository, `deploy/rivo/studio.toml.live.example`) and carry over what is specific to the live host from the current file: `public_url`, `[identity]`, `[notifications]`, `[inference]`, `base_url` and `api_url`, `rancher_url`, `grafana_url`, and the image digests the cluster already pulls. Keep `[plugins] enabled` to what the live host should run. The rc.1 values are:
   - `[clusterops]`: `dry_run_only = false` and `session_host = "10.37.0.16"`. Keep `dry_run_only = true` until the readiness panel in 9.13 has nothing blocking and MiPhi agree.
   - `[compute]`: `gpu_namespaces = ["reva-inference"]`.
   - `helper_image` in `[clusterops.serving]` and `[datasets]`, and `copy_image` in `[models]`: `ghcr.io/ayeed-xec/reva-helper:<VERSION>@sha256:<DIGEST>` from the rc.1 run of the images workflow (section 8).
   - `[datasets]` (9.10), `[models]` (9.12) and `[kaggle]` (11.6).
   - `[booking.aidaptiv]` and `[finetune.aidaptiv]` stay `enabled = false` until MiPhi agree (9.11, 9.14).

   Save it as `~/reva-studio/config/studio.toml.rc1` with `__HOME__` replaced, and check it with the new program: `~/rc1/bin/studio-server --check-config ~/reva-studio/config/studio.toml.rc1`. Fix everything it reports before going on.
4. **Cluster side.** For each feature turned on, do its 9.x section first: the storage claims and `prepare-claims.yaml` (9.10, 9.12), `studio-roles.yaml` and the `reva-studio-console-models` binding (9.13), and the network policy (9.9, 9.12).
5. **nginx.** Install `deploy/reva-studio.conf` from the tarball. It adds the locations for dataset uploads and copies, model parts, console uploads and Kaggle runs. `sudo nginx -t && sudo systemctl reload nginx`.
6. **Swap the configuration.** `mv ~/reva-studio/config/studio.toml ~/reva-studio/config/studio.toml.v0.4.0 && mv ~/reva-studio/config/studio.toml.rc1 ~/reva-studio/config/studio.toml`.
7. **Install.** `~/reva-studio/current/deploy/install.sh reva-studio-v1.0.0-rc.1.tar.gz`. `journalctl --user -u studio-server.service -n 50 --no-pager` shows the migrations being applied.
8. **Check.** `/readyz` answers 200 and `psql "$(cat ~/reva-studio/config/database_url)" -c 'SELECT max(version) FROM _sqlx_migrations'` answers 49. Run `~/reva-studio/current/deploy/smoke-test.sh`, sign in as each persona, read the readiness panel on **Cluster console, Overview**, then take a fresh backup and run the restore rehearsal (section 5) on it.
9. **Rollback.** Rolling back the program alone is not safe after this upgrade (see the table above). To take rc.1 out:
   1. `systemctl --user stop studio-server.service`.
   2. Restore the archive from step 1 into a new database and make it live (section 4). That copy is at migration 33.
   3. Put the old configuration back: `mv ~/reva-studio/config/studio.toml.v0.4.0 ~/reva-studio/config/studio.toml`.
   4. `~/reva-studio/current/deploy/install.sh --rollback` to switch to v0.4.0, then check `/readyz`.
   5. Remove what rc.1 started on the cluster: dataset copy Jobs (`kubectl -n reva-finetune delete jobs -l studio.reva.edu.in/dataset-sync`), private model pods (9.12) and aiDAPTIV pods or Jobs (9.11, 9.14). Claims and their data stay.

   Anything entered between the backup and the rollback is lost; tell people the time of the backup. If `install.sh` put v0.4.0 back by itself because rc.1 never became ready, some migrations may already have run: do sub-steps 1 to 3 all the same before relying on v0.4.0.

## 7. First-party extensions

Every release carries three extensions the team wrote with the Rust extension SDK: **Lab feedback** (`labfeedback`, port 8811), **Notices** (`notices`, port 8812) and **Office hours** (`officehours`, port 8813). Each is its own program in `~/reva-studio/current/bin/` with a systemd user unit in `~/reva-studio/current/deploy/extensions/`. Each listens on `127.0.0.1` only; people reach its pages through the studio. [EXTENSIONS_GUIDE.md](EXTENSIONS_GUIDE.md) explains what they do and how they are built.

### 7.1 Install one

Do these steps once per extension. The example is `labfeedback`; for the others replace the name and the port.

1. Install the unit and start it. Without credentials it only publishes its `plugin.json` and waits.

   ```bash
   install -m 0644 ~/reva-studio/current/deploy/extensions/labfeedback.service ~/.config/systemd/user/
   systemctl --user daemon-reload
   systemctl --user enable --now labfeedback.service
   curl -fsS http://127.0.0.1:8811/plugin.json
   ```

2. In the studio, sign in as an administrator, open **Administration > Manage add-ons**, choose **Add an add-on**, enter the address `http://127.0.0.1:8811/plugin.json` and choose **Continue**.
3. Review the permissions it asks for and approve it. The console then shows the studio address, the installation token and the webhook secret **once**, each with a **Copy** button. Do step 4 before you choose **I have copied them**.
4. Put the three values in the extension's environment file. It lives in the secrets folder, readable only by the deploy user, and never in the repository:

   ```bash
   install -d -m 0700 ~/reva-studio/secrets/extensions
   install -m 0600 ~/reva-studio/current/deploy/extensions/extension.env.example ~/reva-studio/secrets/extensions/labfeedback.env
   nano ~/reva-studio/secrets/extensions/labfeedback.env
   ```

   Replace the three example values with the ones the console shows.
5. Restart the extension and check it:

   ```bash
   systemctl --user restart labfeedback.service
   curl -fsS http://127.0.0.1:8811/healthz
   journalctl --user -u labfeedback.service -n 20
   ```

   The log says "Lab feedback is listening". Within a minute the add-ons page shows the extension as available, and its pages appear under **Add-ons**.

Office hours shows times in India time: its unit sets `OFFICEHOURS_UTC_OFFSET=+05:30`. Change it there if the studio moves to another time zone.

### 7.2 After a release, or if one stops

`install.sh` switches `current` to the new release; restart the extensions so they run the new programs:

```bash
systemctl --user restart labfeedback.service notices.service officehours.service
```

If an extension's pages say "This extension is not responding", check `systemctl --user status <name>.service` and its journal. "is waiting for approval" in the journal means its environment file is missing or incomplete (step 4). "invalid_request_token" answers after a studio key change clear themselves within a minute; if they do not, restart the extension.

To remove an extension, uninstall it on the add-ons page (this deletes its stored data), then run `systemctl --user disable --now <name>.service` and delete its environment file.

## 8. Container images

Five images carry the work that runs outside `studio-server`. Their Dockerfiles are in `deploy/images/<name>/`, and the `Images` workflow builds them on every pull request that touches that folder. It publishes them to GitHub's container registry when a `v*` tag is pushed (the leading `v` is dropped from the image tag, so `v2026.11` publishes `:2026.11`) or when someone runs the workflow by hand and types the tag. It uses the repository's own `GITHUB_TOKEN`; there are no extra secrets.

| Image | Config key | Where it runs | Notes |
|---|---|---|---|
| `ghcr.io/ayeed-xec/reva-notebook-grader` | `[grading] image` | Docker on the studio host | Run by `studio-server` with no network, a read-only disk and user 65534. Holds the notebook libraries plus `nbclient`. |
| `ghcr.io/ayeed-xec/reva-gpu-session` | `[booking.sessions] image` | Cluster, namespace `reva-finetune` | `start-session` starts JupyterLab on port 8888. The studio does not open a route to it yet; see `docs/OPEN_QUESTIONS.md`. |
| `ghcr.io/ayeed-xec/reva-trainer` | `[finetune] trainer_image` | Cluster, namespace `reva-finetune` | `python -m reva_train` runs a LoRA or QLoRA fine-tune. See the trainer notes below. |
| `ghcr.io/ayeed-xec/reva-helper` | `[clusterops.serving] helper_image` | Cluster, namespace `reva-inference` | Has the Hugging Face `hf` command, `sh`, `du` and Python. Downloads models, reports folder sizes and receives models uploaded in the browser (9.13). |
| `ghcr.io/ayeed-xec/reva-pytorch` | `[queue] images` | Cluster, namespace `reva-finetune` | The official PyTorch image with a non-root user added; the queue starts every job with `runAsNonRoot`, which the official image alone fails. |

A tag is published once: the workflow stops if the tag already exists, so publish a new tag for every change. Each run's summary lists every image as `name@sha256:<digest>`. Put the tag and that digest in `studio.toml` (`ghcr.io/ayeed-xec/reva-helper:0.2.0@sha256:...`), and the same for the helper in `deploy/cluster/storage/prepare-claims.yaml`, then restart `studio-server`. The digest is what the cluster pulls, so a re-pushed tag cannot change what runs. Every image runs as a numeric non-root user (10001, or 65534 for the grader).

### 8.1 How the cluster pulls them

The studio host pulls the grader image with Docker. If the package is private, log in once as the deploy user with a GitHub token that has only the `read:packages` scope: `docker login ghcr.io`.

The cluster pulls the other four. If the packages are public, nothing more is needed. If they are private, create an image pull secret from the same kind of token in each namespace that runs an image (`reva-finetune`, `reva-inference`) and attach it to that namespace's default service account:

```bash
kubectl create secret docker-registry ghcr-pull --namespace reva-finetune --docker-server=ghcr.io --docker-username=USER --docker-password=TOKEN
kubectl patch serviceaccount default --namespace reva-finetune --patch '{"imagePullSecrets":[{"name":"ghcr-pull"}]}'
```

Repeat for `reva-inference`. The studio's pods set no `imagePullSecrets` of their own, so the service account is how the secret reaches them. A pod stuck in `ImagePullBackOff` almost always means this secret is missing or its token has expired.

### 8.2 Things to know

- The helper pod has no security settings of its own, so it runs as user 10001. The `data_dir` on each GPU server must be writable by that user, or model downloads fail with a permission error.
- A Hugging Face token kept in the cluster secret named in the download form must hold the key `HF_TOKEN`; the helper reads it from the environment.
- The trainer reads datasets from `/data/datasets/<dataset>` (a `train.jsonl` file or a folder holding one, one JSON object with a `text` field per line) and base models from `/data/models/<name>` before falling back to downloading from Hugging Face. `[finetune] datasets_claim` and `models_claim` mount those two folders read-only, and `artefact_claim` mounts the claim that keeps adapters under `artefact_root`; without `artefact_claim` the adapters vanish when the pod ends. With `models_claim` set the trainer is offline, so every model in `[finetune] models` must already be in that claim. When the two data claims are local volumes on one node, `[finetune] data_node` names that node: only runs on it get them, and runs elsewhere download from Hugging Face. Section 9 sets all four.

## 9. Turn on GPU features on the cluster

GPU booking, fine-tuning and the researcher queue all run their pods in the Rancher project **Fine-tuning**, namespace `reva-finetune`. Do not create other namespaces for them. The model routers in `reva-inference` are not touched. Do the steps in order; each has a check, and the rollback at the end of each step undoes only that step.

Run the `kubectl` commands from a machine with a kubeconfig for cluster `local` (Rancher: **Cluster Management**, cluster `local`, **Download KubeConfig**) and a checkout of the repository at the release you deploy, or from Rancher's **Kubectl Shell** after uploading the files from `deploy/cluster/`. The steps that edit `studio.toml` run on the studio host as the deploy user.

### 9.1 Check the cluster

```bash
kubectl get nodes -L reva.miphi.ai/workload
kubectl get node worker-1 -o jsonpath='{.status.allocatable}{"\n"}'
kubectl get node worker-2 -o jsonpath='{.status.allocatable}{"\n"}'
kubectl get pods -A -o wide --field-selector spec.nodeName=worker-1
kubectl get pods -A -o wide --field-selector spec.nodeName=worker-2
kubectl -n reva-finetune get pvc
kubectl get storageclass
```

Expect `worker-1` labelled `researcher` with `nvidia.com/mig-2g.48gb: 4`, `worker-2` labelled `student` with `nvidia.com/gpu: 2`, one share on each held by the routers in `reva-inference`, and the claims `finetune-datasets` and `finetune-models` in `reva-finetune`. Those two are local volumes on `worker-1` (`/mnt/reva-data/datasets` and `/mnt/reva-data/models`), so only a pod on `worker-1` can mount them. The allocatable `memory` of `worker-1` must cover three queued jobs (3 × 64 GiB), a booked session (16 GiB) and a fine-tune run (32 GiB) on top of the research model; if it does not, lower `memory_mib` in `[queue]` and the ClusterQueue's `memory` quota together.

Find where MiPhi's own pod mounts the two data claims, then look inside them:

```bash
kubectl -n reva-finetune get pods -o custom-columns='NAME:.metadata.name,CLAIMS:.spec.volumes[*].persistentVolumeClaim.claimName'
kubectl -n reva-finetune get pod <finetune-ssh pod> -o jsonpath='{range .spec.containers[0].volumeMounts[*]}{.name} {.mountPath}{"\n"}{end}'
kubectl -n reva-finetune exec <finetune-ssh pod> -- ls <models mount> <datasets mount>
```

The trainer looks for a base model at `/data/models/<last part of the model id>` (for `Qwen/Qwen2.5-0.5B`, the folder `Qwen2.5-0.5B` holding `config.json`) or as a Hugging Face cache folder `models--Qwen--Qwen2.5-0.5B`, and for a dataset at `/data/datasets/<dataset>/train.jsonl`. List in `[finetune] models` only models that are there: the trainer does not download when `models_claim` is set.

### 9.2 Install Kueue

The pinned release is Kueue **v0.20.6** (published 12 November 2026). Its manifest is `https://github.com/kubernetes-sigs/kueue/releases/download/v0.20.6/manifests.yaml`. It serves only the `kueue.x-k8s.io/v1beta2` API, which the files in `deploy/cluster/kueue/` use.

```bash
kubectl apply --server-side -f https://github.com/kubernetes-sigs/kueue/releases/download/v0.20.6/manifests.yaml
kubectl -n kueue-system rollout status deployment/kueue-controller-manager --timeout=300s
```

Check:

```bash
kubectl get crd clusterqueues.kueue.x-k8s.io -o jsonpath='{.spec.versions[?(@.served==true)].name}{"\n"}'
kubectl -n kueue-system get configmap kueue-manager-config -o jsonpath='{.data.controller_manager_config\.yaml}' | grep -A8 frameworks
```

The first prints `v1beta2`; the second lists `batch/job`. Kueue only takes Jobs that carry the label `kueue.x-k8s.io/queue-name`, so booked sessions, fine-tune runs and MiPhi's own pods are not affected.

Rollback (after 9.3's rollback): `kubectl delete -f https://github.com/kubernetes-sigs/kueue/releases/download/v0.20.6/manifests.yaml`.

### 9.3 Create the researcher queue

```bash
kubectl apply -f deploy/cluster/kueue/resource-flavor.yaml
kubectl apply -f deploy/cluster/kueue/cluster-queue.yaml
kubectl apply -f deploy/cluster/kueue/local-queue.yaml
```

Check:

```bash
kubectl get resourceflavor gpu-share-48gb
kubectl get clusterqueue researcher-pool -o jsonpath='{.status.conditions[?(@.type=="Active")].status}{"\n"}'
kubectl -n reva-finetune get localqueue researcher-jobs
```

The ClusterQueue prints `True`. Its quota is the three free 48 GB shares on `worker-1` (the fourth holds the research model), 48 CPUs and 192 GiB of memory. The flavor sends every admitted job to nodes labelled `reva.miphi.ai/workload=researcher`. The studio itself hands a job to Kueue only when the shares are free and the job's time limit (`max_run_hours`) ends before the next booked GPU session that would need one of them, so a queued job never holds a share a booking was promised. Kueue is the second guard, not the first. A long job therefore waits while bookings are close together; the job board says so.

Rollback: `kubectl delete -f deploy/cluster/kueue/local-queue.yaml -f deploy/cluster/kueue/cluster-queue.yaml -f deploy/cluster/kueue/resource-flavor.yaml`.

### 9.4 Create the storage

```bash
kubectl apply -f deploy/cluster/storage/claims.yaml
kubectl -n reva-finetune get pvc researcher-checkpoints finetune-artefacts
```

Both claims use the `longhorn` class (the cluster has no default class). `researcher-checkpoints` is ReadWriteOnce, 500 GiB: every queued job runs on `worker-1`. `finetune-artefacts` is ReadWriteMany, 100 GiB, because fine-tune runs go to whichever node holds the booking. Both show `Bound`.

Then give both folders to the image user (10001) once. A ReadWriteMany Longhorn volume is shared over NFS and Kubernetes does not change its owner for the pod, so this step is needed:

```bash
kubectl apply -f deploy/cluster/storage/prepare-claims.yaml
kubectl -n reva-finetune wait --for=condition=complete job/prepare-studio-claims --timeout=300s
kubectl -n reva-finetune logs job/prepare-studio-claims
```

The log shows both folders as `drwxrwsr-x` owned by `10001 10001`. The job deletes itself ten minutes later. If it stays in `ContainerCreating` with an NFS mount error, the worker lacks Longhorn's ReadWriteMany prerequisite (the NFS client, `nfs-common` or `nfs-utils`); MiPhi installs it on every worker, then run the job again (`kubectl -n reva-finetune delete job prepare-studio-claims` first).

Rollback: `kubectl -n reva-finetune delete job prepare-studio-claims --ignore-not-found` and, only if nothing on them is worth keeping, `kubectl delete -f deploy/cluster/storage/claims.yaml` (Longhorn deletes the data with the claim).

### 9.5 Check the studio's cluster key

The compute key (`~/reva-studio/config/cluster_token` on the studio host) needs, in `reva-finetune`, create, get, list and delete on pods and jobs; at cluster scope, list of nodes. It does not need to list pods in all namespaces: Studio counts GPU use by listing pods in each namespace it knows (`[compute] namespaces` and `gpu_namespaces`, `[booking] reconcile_namespaces`, `[queue] namespace`). A namespace the key may not read, such as `reva-inference` when that is held by another key, is named on the GPU allocation page and its GPUs are not counted. On the studio host, with `kubectl` installed:

```bash
for check in "create pods" "delete pods" "create jobs" "delete jobs" "list jobs"; do
  kubectl --server=https://aistudio.reva.edu.in/k8s/clusters/local --token="$(cat ~/reva-studio/config/cluster_token)" auth can-i $check -n reva-finetune
done
kubectl --server=https://aistudio.reva.edu.in/k8s/clusters/local --token="$(cat ~/reva-studio/config/cluster_token)" auth can-i list nodes
kubectl --server=https://aistudio.reva.edu.in/k8s/clusters/local --token="$(cat ~/reva-studio/config/cluster_token)" auth can-i list pods -n reva-finetune
```

Every line prints `yes`. If one prints `no`, give the key's Rancher user that role (project member of **Fine-tuning**, plus a cluster role that reads nodes) before going on.

### 9.6 Turn the features on in the studio

Edit `~/reva-studio/config/studio.toml`. Add `"booking"`, `"finetune"` and `"queue"` to `[plugins] enabled`, and set these sections (the same values are in `deploy/rivo/studio.toml.example`):

```toml
[compute]
adapter = "kubernetes"
base_url = "https://aistudio.reva.edu.in"
kubernetes_path = "/k8s/clusters/local/"
token_file = "__HOME__/reva-studio/config/cluster_token"
namespaces = ["reva-finetune"]
gpu_resources = ["nvidia.com/gpu", "nvidia.com/mig-2g.48gb", "nvidia.com/mig-1g.24gb"]

[grants]
adapter = "approved"

[booking]
utc_offset = "+05:30"
days_ahead = 3
reconcile_namespaces = ["reva-finetune"]
slices = [
    { id = "R1", node = "worker-1", gpu = 0, mig_instance = 1, size_gb = 48, pool = "researcher", resource = "nvidia.com/mig-2g.48gb", purpose = "Researcher bookings", bookable = true },
    { id = "R2", node = "worker-1", gpu = 0, mig_instance = 2, size_gb = 48, pool = "researcher", resource = "nvidia.com/mig-2g.48gb", purpose = "Researcher bookings", bookable = true },
    { id = "R3", node = "worker-1", gpu = 1, mig_instance = 1, size_gb = 48, pool = "researcher", resource = "nvidia.com/mig-2g.48gb", purpose = "Researcher bookings", bookable = true },
]

[booking.researcher]
opens_hour = 8
closes_hour = 20
slot_hours = 4

[booking.sessions]
namespace = "reva-finetune"
image = "ghcr.io/ayeed-xec/reva-gpu-session:0.2.0@sha256:7a756937550ab7a59b1c42ef2e39e252d5ab8052e45ca2aade2ad8d21a65a394"
command = ["start-session"]
memory_mib = 16384
stop_grace_seconds = 120

[finetune]
namespace = "reva-finetune"
trainer_image = "ghcr.io/ayeed-xec/reva-trainer:0.2.0@sha256:7fa20aedaf3a90f3fffacf04a5e6a78a315ded7de52a4467d8eedb34a53f8543"
trainer_command = ["python", "-m", "reva_train"]
artefact_root = "/artefacts/finetune"
artefact_claim = "finetune-artefacts"
datasets_claim = "finetune-datasets"
models_claim = "finetune-models"
data_node = "worker-1"
memory_mib = 32768
models = [
    { id = "Qwen/Qwen2.5-0.5B", label = "Qwen2.5 0.5B", parameters_millions = 494 },
]

[finetune.student_pool]
node = "worker-2"
slice_resource = "nvidia.com/mig-1g.24gb"
slices = 4
slice_memory_gib = 24
budget_gib = 22
runs_per_slice = 4
run_minutes = 30
max_steps = 200
daily_minutes = 90
runner_command = ["python", "-m", "reva_train.pool"]
runner_memory_mib = 65536
dataset_max_kib = 256
utc_offset = "+05:30"
models = ["Qwen/Qwen2.5-0.5B"]

[queue]
namespace = "reva-finetune"
local_queue = "researcher-jobs"
gpu_resource = "nvidia.com/mig-2g.48gb"
pool_shares = 3
memory_mib = 65536
checkpoint_root = "/checkpoints"
checkpoint_claim = "researcher-checkpoints"
max_run_hours = 72
utc_offset = "+05:30"
images = ["ghcr.io/ayeed-xec/reva-pytorch:0.2.0@sha256:eb29911ebc15e99fcbf87c8dfac241be95df97ae80d49aba97455d8038f52617"]
```

Replace `__HOME__` with the deploy user's home folder. The `gpu` and `mig_instance` numbers of a slice only tie GPU readings to it (usage graphs and idle reclaim); the device plugin chooses which share a pod gets. Read the real numbers with `count by (Hostname, gpu, GPU_I_ID) (DCGM_FI_DEV_FB_USED)` in Prometheus and leave out the share the research model holds. Leave out `[finetune.student_pool]` and `nvidia.com/mig-1g.24gb` until section 9.8 is done. `[grants] approved` has no other setting: researchers start with no hours, ask for them on **Ask for GPU time**, and book against the hours an administrator approves. A teacher's endorsement is optional, and hours charged after approval are not refunded. The balance is kept in the database, so it survives a restart. `data_node = "worker-1"` gives the read-only models and datasets claims only to runs in a researcher booking (R1 to R3 are on `worker-1`); a run on another node gets just `finetune-artefacts` and downloads its base model.

Then:

```bash
systemctl --user restart studio-server.service
journalctl --user -u studio-server.service -n 50 --no-pager
```

The journal shows no `studio.toml` error.

Rollback: take the three names out of `[plugins] enabled`, restart, and remove what the studio left running: `kubectl -n reva-finetune delete jobs,pods -l app.kubernetes.io/managed-by=reva-ai-studio`.

### 9.7 Check each feature once

1. **Booking.** Book R1 for now as a researcher and check in. `kubectl -n reva-finetune get pods -l studio.reva.edu.in/booking -o wide` shows `booking-<id>` `Running` on `worker-1`. Students do not book; they fine-tune in the class pool (9.8).
2. **Fine-tune.** In the researcher's active R1 booking, start a LoRA run of `Qwen/Qwen2.5-0.5B` on a dataset from 9.1. The form warns that the session closes while the run uses the GPU; after starting, `booking-<id>` is gone and the run's pod is on `worker-1` with `/data/models` and `/data/datasets` mounted read-only. `kubectl -n reva-finetune get jobs -l studio.reva.edu.in/finetune-run` shows the job, and `kubectl -n reva-finetune logs -l studio.reva.edu.in/finetune-run --tail=20` prints one `epoch` line per epoch. When it succeeds, the run page lists the adapter under `/artefacts/finetune/<run id>/adapter`. The session does not come back by itself: press **Start session** on the booking and `booking-<id>` runs again until the booking ends. The studio creates the run's job first and closes the session only once the cluster has taken it, so a run the cluster refuses (the start answers 503) leaves the session running. A run whose pod is still `Pending` after 30 minutes is marked **Failed** with "The run waited 30 minutes for the GPU or a storage folder it needs and never started" and its job is deleted; one still `Pending` when the booking ends is **Stopped** with "The run never started before the booking ended".
3. **Queue.** Submit a 1-share job with the `reva-pytorch:0.2.0` image and a short command. `kubectl -n reva-finetune get workloads.kueue.x-k8s.io` shows it admitted, and its pod runs on `worker-1` with `CHECKPOINT_DIR` under `/checkpoints/<user id>/`.

A pod stuck in `Pending` with `Insufficient nvidia.com/...` means the shares are taken: by a booking session (each active booking holds one share, used by its session pod or by a fine-tune run, which closes the session first), by a research model, or by queued jobs. A session started again while a run is still going waits for the run to end.

Booked time is charged only while the booking's GPU is in use: from the minute the session pod (or a fine-tune run or model on the booking) is `Running`, not from check-in. While the pod is `Pending` the booking says "Your session starts as soon as a GPU share is free. You are not charged until it is running." A session that is still `Pending` when the booking ends is charged nothing. If a running session pod fails, finishes, or its node stops reporting, the booking clock deletes it within a minute and starts it again (journal: `the booked session is no longer running`), and the minutes until it runs again are not charged. A session closed by a fine-tune run or a model is not started again by the clock: the holder presses **Start session**.

Bookings are checked against the live cluster. For each slice's node and GPU resource the studio takes the allocatable count, subtracts what pods other than booking sessions and their runs hold (the research model, queued jobs, a stray pod), and refuses a booking that would need more shares than that at its time: "Every GPU share on worker-1 that bookings can use is taken at that time; N are held by work outside bookings." Check-in is refused the same way while the share is held right now; nothing is charged and the holder can try again until check-in closes. If the cluster cannot be read, bookings and check-ins are accepted as before (journal: `GPU shares could not be counted`). To give bookings their shares back, remove the pod that holds them (for example the stray `aidaptiv-test-researcher`).

### 9.8 Class fine-tuning on worker-2

Students fine-tune small models without booking. `worker-2` GPU 0 is split into four 24 GB MIG instances (`nvidia.com/mig-1g.24gb`). The studio keeps one runner pod per instance, `finetune-class-gpu-0` to `finetune-class-gpu-3`, and packs up to four student runs into each by their estimated memory, in a fair queue: runs from a batch with an open lab window go first, then the oldest. GPU 1 keeps the student model and is not touched. Do this in a change window: it needs GPU 0 empty.

1. Check that GPU 0 is free. `kubectl get pods -A -o wide --field-selector spec.nodeName=worker-2` lists no pod holding `nvidia.com/gpu` other than the student model on GPU 1. If one does, stop it first.
2. Start a privileged one-off pod pinned to `worker-2` that can run `nvidia-smi` on the host:

   ```bash
   kubectl -n kube-system run mig-worker-2 --rm -it --restart=Never \
     --image=nvcr.io/nvidia/cuda:12.8.0-base-ubuntu24.04 \
     --overrides='{"spec":{"nodeName":"worker-2","hostPID":true,"containers":[{"name":"mig-worker-2","image":"nvcr.io/nvidia/cuda:12.8.0-base-ubuntu24.04","stdin":true,"tty":true,"command":["nsenter","-t","1","-m","-u","-i","-n","--","bash"],"securityContext":{"privileged":true}}]}}'
   ```

3. In that shell, turn MIG on for GPU 0, reset it, and create the four instances:

   ```bash
   nvidia-smi -i 0 -mig 1
   nvidia-smi --gpu-reset -i 0
   nvidia-smi mig -i 0 -cgi 1g.24gb,1g.24gb,1g.24gb,1g.24gb -C
   ```

   If the reset says the GPU is in use, a process still holds it; find it with `nvidia-smi -i 0` and stop it. `nvidia-smi mig -lgip -i 0` lists the profiles if `1g.24gb` is refused.
4. Restart the device plugin on `worker-2` so it advertises the new instances: `kubectl -n kube-system delete pod -l app.kubernetes.io/name=nvidia-device-plugin --field-selector spec.nodeName=worker-2` (use the label the plugin's pods carry, `kubectl -n kube-system get pods --show-labels | grep device-plugin`).

Check: `nvidia-smi -L` on the host shows four `MIG 1g.24gb` devices under GPU 0, and `kubectl describe node worker-2 | grep nvidia.com` shows `nvidia.com/mig-1g.24gb: 4` and `nvidia.com/gpu: 1`. The student model on GPU 1 still answers.

Survive a reboot: MIG mode stays on across reboots, but the four instances do not. Do it the way `worker-1`'s 2g.48gb instances come back: in the one-off pod, `systemctl list-unit-files | grep -i -e mig -e nvidia` and `ls /etc/nvidia-mig-manager 2>/dev/null` show whether MiPhi uses `nvidia-mig-parted` or a unit of their own. Add GPU 0 of `worker-2` with four `1g.24gb` devices to that same configuration. If `worker-1` has nothing and MiPhi recreates its instances by hand, ask MiPhi to add a oneshot systemd unit on `worker-2` that runs the `nvidia-smi mig -i 0 -cgi ... -C` line above before `kubelet` starts. After the next reboot, repeat the check.

Then in `studio.toml` add `"nvidia.com/mig-1g.24gb"` to `[compute] gpu_resources` and add `[finetune.student_pool]` as in 9.6, and restart the service. Within a minute `kubectl -n reva-finetune get pods -l studio.reva.edu.in/class-gpu -o wide` shows four runner pods `Running` on `worker-2`. Each loads the base models once into `/artefacts/finetune/hf-cache`; a gated model needs a Hugging Face token the image does not carry, so list only open models in `models`.

Check: sign in as a student, open **Fine-tune**, upload a small `.jsonl` dataset and start a run with the usual settings. The run page shows its place in the class queue and then **Running**; when it ends it shows the loss curve and a sample answer. `kubectl -n reva-finetune get jobs` shows a `finetune-<id>` job with no GPU request: it hands the run to a runner and waits for the report.

Rollback: remove `[finetune.student_pool]` and the `mig-1g.24gb` entry, restart the service, and delete the runners with `kubectl -n reva-finetune delete pods -l studio.reva.edu.in/class-gpu`. To give GPU 0 back whole, in the one-off pod run `nvidia-smi mig -i 0 -dci`, `nvidia-smi mig -i 0 -dgi`, `nvidia-smi -i 0 -mig 0` and `nvidia-smi --gpu-reset -i 0`, take GPU 0 out of the reboot configuration, and restart the device plugin on `worker-2`.

### 9.9 Limit the network of reva-finetune

Booking sessions, fine-tune runs, class runners and queue jobs all run in `reva-finetune`. Without a policy, code in one person's session can reach every other pod there (other people's Jupyter servers), the inference engines directly, and Prometheus. `deploy/cluster/finetune-networkpolicy.yaml` denies all traffic in the namespace by default, then allows: DNS for every pod; from pods the studio started (`app.kubernetes.io/managed-by=reva-ai-studio`), HTTPS to the studio host, the inference routers on port 8000 and HTTPS to public addresses (Hugging Face and PyPI), never to a private address; and into a booking session, port 8888 only from the ingress controller and the studio host. Sessions and runs cannot reach each other. Do this in a change window, after 9.6.

1. Check the placeholders against the cluster. `192.0.2.10/32` is the address the cluster sees for the studio host (the same one as in `networkpolicy.yaml`). `kubectl -n reva-inference get pods --show-labels` shows the label the router pods carry (`environment=router` in the vLLM production stack) and `kubectl -n reva-inference get svc -o wide` its container port (8000). `kubectl get ns --show-labels` shows the ingress controller's namespace (`ingress-nginx`; `kube-system` on some Rancher setups) and `kubectl -n kube-system get pods -l k8s-app=kube-dns` lists the DNS pods. Change the file where the cluster differs. If the cluster reaches the internet through a proxy, replace the `0.0.0.0/0` block with the proxy's address and port and set `HTTPS_PROXY` in the images.
2. Check that the network plugin enforces policies: `kubectl -n kube-system get pods | grep -e canal -e calico -e cilium` lists its pods. Flannel alone does not enforce them.
3. Apply: `kubectl apply -f deploy/cluster/finetune-networkpolicy.yaml`, then `kubectl -n reva-finetune get networkpolicy` lists `default-deny`, `allow-dns`, `studio-workloads-egress` and `sessions-from-the-proxy-only`.

Check: in a running booking session, `curl -sS -o /dev/null -w '%{http_code}' https://huggingface.co` answers `200`, `curl -sS https://<studio host>/healthz` answers, and `curl -sS --max-time 5 http://<another session's pod IP>:8888` and `curl -sS --max-time 5 http://rancher-monitoring-prometheus.cattle-monitoring-system:9090` time out. Start a fine-tune run and a class run as in 9.7 and 9.8: both still download their base model and finish.

Rollback: `kubectl delete -f deploy/cluster/finetune-networkpolicy.yaml`.
### 9.10 Datasets

The Datasets page keeps every dataset in a folder on rivo, `[datasets] root`. Uploads and OneDrive copies are written there, and notebooks on rivo see the same folder. rivo does not mount anything from the cluster: the studio copies each version to the cluster by itself, one way, so GPU jobs never read across the network.

- **GPU cluster copy.** Every version of every dataset is copied to the ReadWriteMany claim `studio-datasets` in `reva-finetune` (2 TiB, class `reva-datasets`) as `<dataset id>/v<N>/`. Queued jobs mount the claim read-only with that `subPath` at `/datasets/<name>/`.
- **aiDAPTIV copy.** Shared (REVA) datasets, and Mine: shared datasets that someone with `datasets.store_more` marked **Use in aiDAPTIV**, are also copied to the `finetune-datasets` claim (the local volume on `worker-1`, `/mnt/reva-data/datasets` on the host) as `studio/<name>/v<N>/`. aiDAPTIV pods see it read-only at `/data/datasets/studio/<name>/v<N>/`. Only the newest version is kept there. Every aiDAPTIV user sees the same folder, so private and hidden datasets never go there (the page says so). Hiding, deleting or unmarking a dataset removes its aiDAPTIV copy.
- **How a copy runs.** For each copy the studio starts a short Job in `reva-finetune` with the helper image (`ghcr.io/ayeed-xec/reva-helper`, labelled `studio.reva.edu.in/dataset-sync`). The Job downloads the version from `<public_url>/api/datasets/sync/files` as one archive, using a one-time token that only works while that Job runs. It writes into `<folder>.partial`, checks the number of files and bytes, then renames it into place. The aiDAPTIV copy is pinned to `worker-1`. Removals are Jobs too. At most four run at once.
- **What people see.** The owner and admins see, on the dataset's page, **Being copied to the GPU cluster**, **Ready for GPU jobs**, or a failure with its reason. A failed copy is tried again by itself after 1, 2, 4, 8 and 16 minutes, then waits for someone to press **Try again** on the page. A queued job that names a dataset that is not ready yet is refused at submit with "still being copied to the GPU cluster" (409 `dataset_not_ready`). One that was already queued waits at admission without holding up the jobs behind it. Class runs read their small dataset from rivo, so they never wait.

1. Check the storage MiPhi created (these are in `deploy/cluster/storage/claims.yaml` so a rebuilt cluster gets the same): the class `reva-datasets` (Longhorn, 2 replicas, `Retain`, expandable), the Longhorn recurring job `reva-datasets-daily` (a snapshot at 21:00 UTC, 7 kept) and the claim.

   ```bash
   kubectl get storageclass reva-datasets
   kubectl -n longhorn-system get recurringjobs.longhorn.io reva-datasets-daily
   kubectl -n reva-finetune get pvc studio-datasets finetune-datasets
   ```

   Both claims show `Bound`. On a new cluster, `kubectl apply -f deploy/cluster/storage/claims.yaml` creates them. A storage class cannot be changed in place: if `apply` reports that its parameters differ, leave the existing one.
2. Give the folders to the image user (10001): `kubectl apply -f deploy/cluster/storage/prepare-claims.yaml` as in 9.4, then read its log. Besides the two claims in 9.4 it shows `studio-datasets` as `drwxrwsr-x 10001 10001`, the root of `finetune-datasets` with group 10001 and the set-group bit (its owner is unchanged), and `finetune-datasets/studio` as `drwxr-sr-x 10001 10001`. Without the group on the root, Kubernetes would change the group of every file on that local volume each time a copy Job starts.
3. In `studio.toml`, add `"datasets"` to `[plugins] enabled` and the `[datasets]` section from `deploy/rivo/studio.toml.example`. Copies need `[compute]` (9.5) and `public_url`.
   - `claim` (default `studio-datasets`) is the GPU cluster claim; `aidaptiv_claim` (default `finetune-datasets`) is aiDAPTIV's. Set either to `""` to turn that copy off. With `claim = ""`, a job that names a dataset is refused with a plain message. Both must be valid claim names and must differ.
   - `aidaptiv_node` (default `worker-1`) is the node that holds the aiDAPTIV volume. `namespace` (default `reva-finetune`) is where the claims and copy Jobs are. `helper_image` defaults to the pinned helper image.
   - `student_quota_gib` and `researcher_quota_gib` are the storage each person gets (students 2 GB; researchers, faculty and admins 50 GB); `max_file_gib` is the largest single file. Leave out `[datasets.onedrive]` until 11.4 is done.
4. Put `STUDIO_DATASET_ROOT=/var/lib/reva-studio/datasets` (the same folder as `root`) in `/etc/reva-studio/jupyterhub.env` and restart the hub, so **Add to notebook** can mount datasets at `~/datasets/<name>/`.
5. Install the nginx site from the release (`deploy/reva-studio.conf`). Uploads to `/api/datasets/uploads/` are streamed to the studio, up to 10 GB a file. `/api/datasets/sync/files` streams archives to the copy Jobs for up to six hours. `sudo nginx -t && sudo systemctl reload nginx`.
6. `studio-server --check-config`, then `systemctl --user restart studio-server.service`. After an upgrade from a version without copies, the first time anyone opens the Datasets page the studio queues a copy of every existing dataset; expect one Job per version, four at a time.

Check: sign in as a student, open **Learn, Datasets**, **Add a dataset** with a small CSV and save it. The page shows the first rows, and under **GPU copies** **Being copied to the GPU cluster**, then **Ready for GPU jobs** within a few minutes (`kubectl -n reva-finetune get jobs -l studio.reva.edu.in/dataset-sync` shows the Job while it runs). **Add to notebook**, start a notebook server, and `ls ~/datasets/<name>/` lists the file. As a researcher, queue a job with the dataset's short name under **Datasets**; inside the job `ls /datasets/<name>/` lists it. As faculty, add a Shared (REVA) dataset: its page shows **Ready in aiDAPTIV** and the path, and in an aiDAPTIV pod `ls /data/datasets/studio/<name>/v1/` lists it. As an admin, **Administration, Dataset storage** shows the student's use.

A copy that keeps failing: the page shows the reason to the owner and admins. Common ones are the claim being full (expand it: the class allows it), the Job not reaching `<public_url>` (the `studio-workloads-egress` policy in 9.9 allows 443; the helper image must trust rivo's certificate), and the files on rivo changing during the copy. `kubectl -n reva-finetune logs job/<name>` shows the Job's own words. Press **Try again** once fixed.

Storage requests: a person asks for more on the Datasets page. The request appears on **Administration, Requests** for anyone with `datasets.oversee` (Admin). Approving adds the amount asked for on top of their usual limit.

Hidden datasets: faculty and admins can hide any shared dataset with a reason. Only its owner then sees it, and the dataset lists who hid it and why. Every hide and show is also a row in `datasets_audit`.

Backups: the dataset files are deliberately not in `studio-backup`, which stays small enough to restore in minutes. There are two copies of every version:

- the rivo folder `[datasets] root`, which is the one the studio writes;
- the `studio-datasets` volume, which holds two Longhorn replicas on different nodes plus seven daily snapshots.

The records (names, versions, who may see what, the copy state) are in the database and are in `studio-backup`. The aiDAPTIV folder is not a backup: it holds only the newest version of some datasets.

- **To rebuild the rivo folder from the cluster**, scale nothing down. Run a Job like `prepare-studio-claims` that mounts `studio-datasets` read-only, `tar` the folders out with `kubectl exec ... -- tar -C /claim -cf - . | tar -C /var/lib/reva-studio/datasets -xf -`, and restart the studio.
- **To restore one deleted version on the cluster**, revert the volume to a snapshot in the Longhorn UI, or clone a snapshot to a new volume and copy the folder.
- **After the rivo folder is restored from elsewhere**, run `UPDATE datasets_syncs SET state = 'pending', attempts = 0, next_at = now() WHERE state <> 'running';` in `psql`. The next pass copies everything again.

Rollback: remove `"datasets"` from `[plugins] enabled` and restart. The pages and the notebook mounts go, and copies stop; the files and records stay. To take the studio's folder out of aiDAPTIV, delete `studio/` on `finetune-datasets`. Removing `studio-datasets` with `kubectl` does not remove its volume (the class keeps it, `Retain`); delete the Longhorn volume by hand only if nothing on it is worth keeping.

**Load the library datasets after install.** Library labs such as C01 read their dataset from `~/datasets/<slug>/`, and the dataset library starts empty, so do this once after every fresh install and after uploading a bundle with new labs:

1. Put the `dataset-<slug>-v1.zip` files where rivo can download them over HTTPS (the lab-content release, or any internal web server). Each zip holds one top folder named after the slug, with the files the notebooks read, such as `ai4i2020.csv`.
2. In `studio.toml`, under `[datasets]`, set `library_source = "https://<where the zips are>/dataset-{slug}-v1.zip"`. `{slug}` is replaced by each lab's `library_slug`. Without it the studio downloads each lab's `source_url`, which for most labs is a web page and is refused with a message that says so. `studio-server --check-config`, then restart.
3. Sign in as an administrator. **Administration, Lab library**, **Add every lab's datasets**, or on one lab's page under **Dataset**, **Add this lab's datasets**. Each dataset is added as a Shared (REVA) dataset with the lab's licence and is recorded in `datasets_audit` as `imported` and in the audit log. A dataset already in the library is left as it is. A failed download names the dataset and says why (the address, the HTTP status, or that it could not be reached); fix it and press the button again.

Check: open C01 in the browser and run its first cell; `Path.home() / "datasets" / "ai4i-2020-maintenance"` exists. Notebooks in the browser get a lab's declared dataset and the datasets the student added with **Add to notebook**, up to **Administration, Features**, Notebooks, **Datasets in browser notebooks** (200 MB by default). Above that, the lab page tells the student the lab needs a server notebook.

### 9.11 aiDAPTIV sessions from a booking

MiPhi's aiDAPTIV (Phison) fine-tuning sessions run on `worker-1` in `reva-finetune`, one per offload drive. Studio can start one when a researcher checks in to a booking and stop it when the booking ends. It stays off until MiPhi agrees (the questions are in IT_HANDOVER section 11). The capacity view works without it.

1. **Connect details.** In `[clusterops]` set `session_host = "10.37.0.16"`. `session_port` defaults to `32222`; leave it out unless MiPhi move the SSH port. Researchers see `ssh -p 32222 <user>@10.37.0.16` on their booking, and the cluster console shows the same address.
2. **Check MiPhi's settings.** `kubectl -n reva-finetune get configmap finetune-config -o yaml` must list `offload_claims` (`finetune-offload-slot-1..4`, or the names separated by commas), `home_size` (such as `50Gi`), `home_storage_class` (such as `longhorn`) and `idle_timeout_seconds`. `node_label` is optional; without it the capacity view counts the slices of the servers labelled `reva.miphi.ai/workload=researcher`. `kubectl -n reva-finetune get configmap finetune-pod-template -o jsonpath='{.data.pod\.yaml}'` must use `${USER_ID}` (the researcher's cluster user name), `${HOME_CLAIM}`, `${OFFLOAD_CLAIM}` and `${IDLE_TIMEOUT_SECONDS}`, and name the pod `aidaptiv-${USER_ID}`. Studio refuses a template that leaves any other `${...}` unfilled.
3. **Capacity view.** Open **Cluster console, Fine-tuning sessions**. The aiDAPTIV capacity panel shows the sessions in use out of the number of offload drives, who holds each drive, how the researcher server's slices are split, and how full each offload drive is. "Not reported" means Prometheus has no `kubelet_volume_stats_used_bytes` for the drive, which is normal for local volumes. The Grafana link searches for the NVMe Offload dashboard; to link the dashboard itself, set `offload_dashboard = "https://<grafana>/d/<id>"` in `[clusterops]`. Admins who can read the cluster also see a short card on **Monitoring and alerts**.
4. **Turn on booking (only after MiPhi agree).** Add to `studio.toml`:

   ```toml
   [booking.aidaptiv]
   enabled = true
   stop_grace_seconds = 30
   ```

   Restart (`systemctl --user restart studio-server.service`). Then on **Administration, Features**, under Booking, switch on **Researchers can book aiDAPTIV sessions** and **Save**. Both are needed: the setting says the cluster is ready, the switch lets admins pause it without a restart. Studio's cluster key must be able to create and delete pods, and create persistent volume claims, in `reva-finetune`. `[clusterops]` must be set; the studio does not start if `[booking.aidaptiv]` is on without it.
5. **Check once.** As a researcher whose **Cluster access** is on (People page), the booking page says "aiDAPTIV: N of 4 free". Choose **aiDAPTIV session**, book the current time and check in. `kubectl -n reva-finetune get pod aidaptiv-<user>` is `Running`, `kubectl -n reva-finetune get pvc finetune-home-<Rancher user id>` is `Bound`, and the booking shows the command to connect. Press **End session**: the pod is deleted within the grace time. The home folder is kept.

What the researcher sees: students never see aiDAPTIV. A researcher without cluster access sees why they cannot choose it. If all sessions are in use at check-in, the booking says so and the session starts as soon as one ends, while the booking lasts; the studio retries every minute. The GPU idle rule does not stop an aiDAPTIV session; the template's own idle timeout does. A session someone started by hand (`aidaptiv-<user>` already running before the booking) is left alone and the booking says so.

Rollback: switch **Researchers can book aiDAPTIV sessions** off on the Features screen. New aiDAPTIV bookings stop at once; bookings already made still start and stop as booked. To stop everything, set `enabled = false` in `[booking.aidaptiv]`, restart, and delete what is left with `kubectl -n reva-finetune delete pod aidaptiv-<user>` for each session that should not keep running. Home folders are not deleted.

### 9.12 Researchers' own models

Researchers add a model from Hugging Face or from their computer on **Compute, My models**, test it on their own booked share (R1 to R3), and ask for it to be shared. Their files live on one ReadWriteMany claim, `researcher-models` in `reva-finetune` (2 TiB, `longhorn`), written through `[models] root` on rivo, like datasets in 9.10. During a booking, **Start on my booking** runs vLLM on that share as `private-model-<id>`; the studio's model gateway sends that researcher's calls for `private/<name>` straight to the pod's address on port 8000 with a key only the studio holds. Nobody else can see or call it, and the pod stops when the booking ends. Starting it closes the booking's notebook session; the session comes back with **Start session** once the model is stopped.

1. Create the claim (it is in `deploy/cluster/storage/claims.yaml`): `kubectl apply -f deploy/cluster/storage/claims.yaml`, then `kubectl -n reva-finetune get pvc researcher-models` shows `Bound`.
2. Mount the claim's share on rivo at `/var/lib/reva-studio/models`, as in 9.10 step 2. It must be writable by the user `studio-server` runs as.
3. The studio calls the pod by its address, so rivo must reach pod addresses in `reva-finetune` on port 8000 (IT_HANDOVER 11). `deploy/cluster/finetune-networkpolicy.yaml` has `private-models-from-the-studio-only`, which lets only the studio host (`192.0.2.10/32`, change it as in 9.9) in on 8000. Apply the file again: `kubectl apply -f deploy/cluster/finetune-networkpolicy.yaml`.
4. In `studio.toml`, add `"models"` to `[plugins] enabled` and the `[models]` section from `deploy/rivo/studio.toml.example`. `[[models.publish]]` for `researcher` copies approved models into `finetune-models` on `worker-1`, which is `/mnt/reva-data/models` there; the engine then sees it under `/data/models/<name>`. Add a target for `student` only when a claim for the student models folder on `worker-2` exists.
5. Install the nginx site from the release (`deploy/reva-studio.conf`): model files are sent in 8 MB parts to `/api/models/models/<id>/files/`, which the site allows up to 16 MB a part. `sudo nginx -t && sudo systemctl reload nginx`.
6. `studio-server --check-config`, then `systemctl --user restart studio-server.service`.

Check: as a researcher with a booking that is running, add `Qwen/Qwen2.5-0.5B-Instruct` from Hugging Face. The model page lists its checks (config, architecture, tokenizer, size, GPU memory) and becomes **Ready**. **Start on my booking**: `kubectl -n reva-finetune get pods -l studio.reva.edu.in/private-model -o wide` shows the pod on `worker-1`, and after a few minutes **Ask your model** answers. As another researcher, calling `private/<name>` through `/api/gateway/v1` answers 404.

Sharing: **Ask to share it** sends a card (name, source, licence, who may use it, why). It appears on **Administration, Requests** for anyone with `models.review` (Admin). **Approve** copies the files to the tier's models folder (a job `model-copy-<id>`, pinned to `worker-1`); when it is done the request shows **Turn it on in the cluster console**, which opens **Add an engine** filled in. Add, review and apply it as any other serving change (practice mode applies). The request shows **Shared** once the tier lists the model. **Decline** and **Stop sharing** need a note, and the researcher is told each decision. **Stop sharing** blocks calls at once; remove the engine in the cluster console to free its GPU memory. Students can be offered a model only when **Administration, Features** allows student sharing. An admin may offer their own model to students even when that switch is off. To replace a model people use now instead of adding an engine, press **Switch model** on an engine of that tier: the model folder and name are filled in there too. BERT-style embedding models (`BertModel`, `RobertaModel`, `XLMRobertaModel`) pass the checks and are shared under a name containing `embed`, so the gateway marks them as embedding models. With `gpu_gib` set on a tier's `[[models.publish]]`, the model page and the requests list warn when a model needs more GPU memory than one engine of that tier has.

Rollback: remove `"models"` from `[plugins] enabled` and restart. Private engines stop when their booking ends; delete any left with `kubectl -n reva-finetune delete pods -l studio.reva.edu.in/private-model`. The files and records stay.

### 9.13 Add models from the console, and leave practice mode

The cluster console can bring a model onto the GPU servers and serve it without SSH or Rancher. This is the admin's way; researchers' own models (9.12) reach a tier through an approved share request instead. Open **Cluster console, Model files, Add a model**. The steps are: choose a tier and where the model comes from (Hugging Face, or a folder on the admin's computer); wait until the files are on every server of the tier and the model check passes; serve it by replacing the model of an engine or by adding an engine; check that the tier's router lists it.

What the studio needs for this:

1. **The helper image.** Publish `reva-helper` (section 8) and set its tag and digest in `studio.toml`:

   ```toml
   [clusterops.serving]
   tiers = ["student", "researcher"]
   data_dir = "/mnt/reva-data"
   helper_image = "ghcr.io/ayeed-xec/reva-helper:<VERSION>@sha256:<DIGEST>"
   upload_dir = "/var/lib/reva-studio/model-uploads"
   max_upload_gib = 500
   gpu_memory_gib = 96
   ```

   `data_dir` is the folder on each GPU server that holds `models/`; on rivo it is `/mnt/reva-data`. `upload_dir` is on the studio host and must have room for the largest model; leave it out to turn uploads off. `gpu_memory_gib` is the memory of one GPU and is used only to warn when a model will not fit.
2. **nginx.** Uploads are sent in 16 MiB parts. `deploy/rivo/nginx/reva-studio.conf` has a location for `/api/clusterops/models/uploads/` that allows 64 MiB bodies and does not buffer them. Copy it into the live site and run `sudo nginx -t && sudo systemctl reload nginx`.
3. **Cluster rights.** Load `deploy/cluster/rancher/studio-roles.yaml` again (`kubectl apply -f`). It adds `reva-studio-console-models`, which is bound in `reva-inference` only: `kubectl create rolebinding reva-studio-console-models -n reva-inference --clusterrole=reva-studio-console-models --user=<console user id>`. The console write roles also gained `persistentvolumes` and `persistentvolumeclaims` create, for adding an engine's model volume (`docs/SECURITY_REVIEW.md`, steps 7 and 8). Since v1.0.0-rc.2 the models role also deletes `pods`, `services` and `deployments` and gets and patches `cacheservers` in `reva-inference` (replacing an engine), and the cluster read role gets `customresourcedefinitions` (the Model serving page). The full set the readiness panel checks, in `reva-inference` unless marked cluster-wide:

   | Resource | Verbs |
   |---|---|
   | `jobs` | create, list |
   | `pods` | list, delete |
   | `pods/log` | get |
   | `pods/proxy` | get, create, update |
   | `services` | list, delete |
   | `services/proxy` | get |
   | `secrets` | create, patch, delete |
   | `vllmruntimes` | list, create, patch, delete |
   | `cacheservers` | get, patch |
   | `deployments` | list, delete |
   | `persistentvolumeclaims` | get, list, create |
   | `persistentvolumeclaims` (cluster-wide) | list |
   | `persistentvolumes` (cluster-wide) | get, create |
   | `customresourcedefinitions` (cluster-wide) | get |
   | `nodes` (cluster-wide) | list |

   Ask the cluster administrator for all of them at once. Without `pods/log` the Model files page still loads, but folder checks show **Log not readable** and downloads show no progress. Without `customresourcedefinitions` the Model serving page still lists the engines and marks the add-on check **Unknown**.
4. **Gated models.** Save a Hugging Face token (read access is enough) on **Administration, Connections, Hugging Face** and press **Check connection**. The studio keeps it encrypted. When a download starts, the console writes it into a secret named after that download (`model-download-<time>`) in `reva-inference`. The helper reads it as the `HF_TOKEN` environment variable, and the console deletes the secret when the Model files page next sees the download finished. It is never on a command line, in the change history or in a log. Since v1.0.0-rc.2 the shared secret `reva-hf-token` is no longer used: delete it if it exists (`kubectl delete secret reva-hf-token -n reva-inference`). A download that names its own token secret must use a name starting with `hf-`. Downloads arrive in a hidden `.<folder>.partial` folder and take the folder's name only when complete, so a failed download never looks ready and a retry resumes it.

Then restart the studio so it reads the `studio.toml` changes from step 1 (the Hugging Face token needs no restart), and open **Cluster console, Overview**. The panel **Ready to leave practice mode?** checks:

| Check | What it looks at | When it blocks |
|---|---|---|
| The helper image has the download tool | `helper_image` is the studio's `reva-helper` image, pinned by digest | It is another image (a warning if it is not pinned) |
| The helper image can be fetched | The registry answers for the image | The registry has no such image (a warning if it is private) |
| Helper programs start on the cluster | Helper pods already in `reva-inference` | One of them could not pull the image |
| Cluster rights | One access review for each right the model steps use | Any right is missing |
| data_dir is the folder the engines read | The folder each engine's model volume points at | An engine reads its model from outside `data_dir` |
| Model uploads have a staging folder | `upload_dir` exists and can be written | It is set but cannot be written (a warning if it is not set) |
| A Hugging Face token is saved | Whether a token is saved | Never; without one only public models download |

Practice mode can be turned off when nothing blocks and the first and fourth checks are green.

When nothing blocks and MiPhi agree, leave practice mode:

1. In `studio.toml`, set `dry_run_only = false` under `[clusterops]`.
2. `studio-server --check-config`, then `systemctl --user restart studio-server.service`.
3. On **Model files**, press **Check folder sizes** for one server. When the check finishes it lists the folders under `models/`, and the readiness panel shows that helper programs start.
4. Add a small public model (for example `BAAI/bge-small-en-v1.5`) to the student tier from Hugging Face, check its folder, and stop there: do not serve it unless an engine is free.

Rollback: set `dry_run_only = true` and restart. Nothing on the cluster changes; helper Jobs that are running finish on their own, and finished Jobs are deleted after seven days. Folders already copied stay; delete them on **Model files** while practice mode is off, or leave them.

Uploads stay in `upload_dir` until an admin discards them on **Model files**. A failed copy is retried by the studio's job queue for up to 30 attempts; it continues from the bytes the helper already has.

### 9.14 aiDAPTIV fine-tuning runs

Researchers can train a model too large for their GPU booking on MiPhi's aiDAPTIV engine: a GPU share plus an SSD offload drive. In **Compute, Fine-tune, New run** they choose **aiDAPTIV (GPU + SSD offload, for large models)**; the form suggests it when the model's estimated memory is above the GPU share. aiDAPTIV runs LoRA or a full fine-tune and needs no booking. Students never see it.

What Studio creates for each run, in `reva-finetune`:

- A Job `aidaptiv-job-<run id>` (the run id without its dashes) labelled `kueue.x-k8s.io/queue-name: researcher-jobs`, created suspended so Kueue admits it. It asks for one `nvidia.com/mig-2g.48gb`, runs on the nodes labelled `reva.miphi.ai/workload=researcher`, pulls the image `IfNotPresent`, never retries, and is stopped at `max_hours`. Finished Jobs are deleted after 7 days.
- The pod is privileged. Studio's start script reads the kubelet's device record (mounted read-only at `/run/reva-gpu/kubelet_internal_checkpoint`), finds the one GPU share Kubernetes gave this pod, removes every other `/dev/nvidiaN`, and makes `CUDA_VISIBLE_DEVICES` "0" mean that share. If it cannot be sure, it stops before training and the run fails with the reason. Its log lines start with `reva: `.
- One SSD offload drive: the first free `finetune-offload-slot-N`, mounted at `/data/offload`. Bookings' aiDAPTIV sessions (9.11) and runs share the four drives: queued and running Jobs hold their drive, so the two together never use more than four. The run writes to `/data/offload/<run id>` and removes it when it ends.
- The models and datasets folders read-only; outputs go to the researcher's artefacts folder under `artefact_root/<run id>` (LoRA adapters and checkpoints, or the full model's weights).
- `env_config`, `exp_config` and the dataset settings are written by Studio from typed, checked fields, never from text the researcher types as YAML, and passed to `/usr/bin/miphiai --env_config ... --exp_config ...`.

1. **Before turning it on.** 9.11 works (`[booking.aidaptiv] enabled = true`, `[clusterops]` set), Kueue's `researcher-jobs` queue exists (9.3), and MiPhi have said which image to use and that the pod may be privileged.
2. **Settings.** In `studio.toml` fill in `[finetune.aidaptiv]` (IT_HANDOVER 7.1) and set `enabled = true`. `[finetune]` needs `artefact_claim`, `datasets_claim` and `models_claim`. Run `studio-server --check-config`, then `systemctl --user restart studio-server.service`. The studio does not start if `[finetune.aidaptiv]` is on without 9.11.
3. **Look at the Job before any researcher runs it.** Admins hold **Preview the large-model training job before it runs** (`finetune.inspect_jobs`). Signed in as an admin, copy the `__Host-studio_session` cookie from the browser and run:

   ```bash
   curl -sS -X POST https://<studio host>/api/finetune/aidaptiv/dry-run \
     -H 'Content-Type: application/json' -H 'Origin: https://<studio host>' \
     --cookie '__Host-studio_session=<cookie>' \
     -d '{"name":"check","engine":"aidaptiv","template":"lora","base_model":"<model id>","dataset":"<dataset path>","lora_rank":16,"epochs":1,"data":{"strategy":"qa","question_key":"question","answer_key":"answer"}}'
   ```

   It answers with the Job name, the offload drive it would use, the three config files and the Job itself, and starts nothing. Ask MiPhi to compare `files.exp` with their template; change `[finetune.aidaptiv.training]` and repeat until they agree.
4. **Check once.** As a researcher, start a small LoRA run on aiDAPTIV. `kubectl -n reva-finetune get job aidaptiv-job-<run id>` is admitted and its pod `Running`; `kubectl -n reva-finetune logs job/aidaptiv-job-<run id> | grep '^reva: '` says which GPU share it pinned. The run page shows **Training progress** (step and loss, read from the log every minute). When it ends the artefacts are listed and **Cluster console, Fine-tuning sessions** shows the drive free again.

If a run fails, its page gives the reason from the last `reva: ` line when there is one; otherwise read `kubectl -n reva-finetune logs job/aidaptiv-job-<run id>`. **Stop** on the run page deletes the Job and its pod (the drive is free within the grace time).

Rollback: set `enabled = false` in `[finetune.aidaptiv]` and restart. New aiDAPTIV runs are refused; runs already started keep going until they end. To stop them: `kubectl -n reva-finetune delete job -l app.kubernetes.io/managed-by=reva-ai-studio,studio.reva.edu.in/engine=aidaptiv` then delete their pods (`kubectl -n reva-finetune delete pod -l batch.kubernetes.io/job-name=aidaptiv-job-<run id>`). Remove leftover `/data/offload/<run id>` folders on the drive only if the run never reached its own clean-up.

### 9.15 GPU usage by person

**Monitoring and alerts, GPU usage by person** (`/admin/monitoring/usage`, permission `monitoring.view_usage`, held by admins) answers who used how much GPU. It counts booked sessions (`active`, `completed` and `reclaimed` bookings, aiDAPTIV sessions included) and fine-tuning runs that hold their own GPU (class-pool and aiDAPTIV runs; a run inside a booking is already counted by its booking). Each uses its recorded start and end, else the booked or admitted window, and one still running counts up to now; days are India time, and two sessions at once both count. The records stay in the database, so the report goes back as far as the studio's own history. **Export CSV** is written to the audit log. The **Cluster use not started by the studio** panel is different: it reads `DCGM_FI_DEV_FB_USED` from Prometheus summed per namespace and pod over 10 days, leaves out the model servers and the studio's own Jobs, is not tied to a person, and cannot go further back than Prometheus keeps data. Rollback: migration 0050's down file removes the two `monitoring_*` views and the permission.

### 9.16 GPU card loans

The cards and their engines are listed in `[[booking.cards]]` (see `deploy/k8s/gpu-lending/README.md`). On a node with more than one card, the device plugin can start an engine on either card, so the studio does not trust the `engine` written next to a card. Before it lends a card there, it reads the DCGM exporter's pod labels from Prometheus (`DCGM_FI_DEV_FB_USED{pod=...}`), finds the engine whose pod holds that GPU, and stops that engine. The engine it stopped is kept in `booking_cards.engine`, and the same engine is started again when the card is restored.

- If an engine is running but no GPU reports its pod, or Prometheus cannot be read, nothing is drained. The studio log says `the card is not lent: its engine's GPU is unknown` with the reason, every minute until the booking ends. Check that the DCGM exporter has its Kubernetes pod mapping on (`kubectl -n gpu-monitoring logs -l app=nvidia-dcgm-exporter | grep -i kubernetes`).
- If a card is still `reslicing` 15 minutes after the layout Job was first sent, or its booking ends first, the studio gives up: it writes the serving layout back, starts the stopped engine, sets the card to `serving` and ends the booking with a reason the booker sees on their bookings list. The log says `card loan gave up re-slicing`. Look at `journalctl -u reva-mig-layout.service` on the node for why the layout was refused (usually "GPU N is busy").

## 10. Model API keys

Everyone gets their model key from the studio only: **My account, Access keys** for students and faculty, **AI models, Access keys** for administrators and researchers. The page shows the address for their code (`<public_url>/api/gateway/v1`, taken from `[server] public_url`), the models their key can use, and the setup for opencode, curl, Python and other OpenAI-compatible tools. Nobody needs a Rancher key to call a model.

- Rules: **Settings, Access key rules** (`gateway.configure`) sets keys per person (1 to 50, 5 by default), the usual and longest key lifetime (1 to 365 days, 90 and 180 by default), requests a minute for each key (1 to 6,000, 60 by default) and a daily token budget for each role (1,000 to 1,000,000,000, empty for no limit). Every change is in the audit log.
- Limits on the request path: a key over its requests a minute gets 429 `key_rate_limited` with `Retry-After`, checked before anything is written, so such refusals are not counted in the key's usage; a person whose keys used their role's daily tokens gets 429 `key_budget_exhausted` with `Retry-After` until midnight India time, and an answer is cut to the tokens left. Only requests made with a key count; Chat, the Playground and lab notebooks do not. The minute count is kept in the server's memory, so it starts again after a restart.
- Classes first: with **Class work goes before access keys** on, key requests use the Playground class of the queue, so live classes, graded labs and the tutor are served first, in that order. While class work waits, every fifth turn goes to the longest-waiting Playground or key request, so keys are never stuck; live classes and graded labs are never reordered between themselves. Off, key requests queue with graded lab work. The queue place and wait shown in refusals are estimates.
- Restricted labs: with **Pause student keys during restricted labs** on, a person's key gets 403 `key_paused_in_lab` while a confirmed lab of a batch they are enrolled in is running (by the timetable) and one of its experiments has AI help **Hints only** or **Off** (a timetable entry without a lab version uses the lab's latest published version). Enrolment decides, not the global role, so a student who is also a researcher is paused. People who teach that batch (a batch role) or hold `planner.manage` are not. The message names the lab and when it ends. The pause covers personal access keys only; AI chat, the Playground and the notebook AI in the studio follow their own settings. If the timetable cannot be read, key requests from students and people with no role get 503 `labs_unavailable`; other roles carry on.
- Oversight: **AI models, Everyone's access keys** lists every key with its holder, role, use and state, and revokes one with a reason. **Reports, Token usage** shows use by key and by person. A disabled account's keys stop at once and are marked revoked.
- The address on the page is wrong: it comes from `[server] public_url` in `studio.toml`. Correct it, run `studio-server --check-config` and restart.

- Who reaches what: everyone reaches the student router's models. People with `gateway.use_research_models` (the Researcher role) also reach the researcher router's models, with their key, in the Playground or signed in. Lab tokens stay on the student router.
- A researcher sees only student models: check that `[inference.researcher]` is in `studio.toml`, and that the person holds the Researcher role on the studio's roles page. Then run `studio-server --check-config` and restart.
- Researcher models answer 503 or the list lacks them while student models work: the router user behind `[inference.researcher] token_file` has lost Inference Researcher on the Inference project, or its key expired. Check with `curl -sS -H "Authorization: Bearer $(cat <token_file>)" https://aistudio.reva.edu.in/researcher/v1/models`: 401 or 403 means the key or the role (MiPhi); a list means the studio side.
- A person's key stops working when they lose `gateway.use` or the key expires; they make a new one on the same page.

### 10.1 Using the API from developer tools

The gateway speaks the OpenAI Chat Completions API at `<public_url>/api/gateway/v1`, tool calling (function calling) included, so coding tools that take an "OpenAI-compatible" provider work with an access key: opencode, the Vercel AI SDK, the OpenAI SDKs, Continue, Cline and others.

What a developer needs:

1. **Base URL**: `https://aistudio.reva.edu.in/api/gateway/v1` (the address shown on **AI, Access keys**).
2. **An access key**: **AI, Access keys**, **Create a key**. It starts with `studio-key-` and is shown once. Keep it in an environment variable, never in a file that is committed.
3. **A model name**: one of the names on **AI, Available models**, or from `GET /api/gateway/v1/models` with the key.

An opencode example, `opencode.json` in the project or `~/.config/opencode/opencode.json`. The key is read from the environment (`export REVA_STUDIO_KEY=...` in the shell), so the file holds no secret:

```json
{
  "$schema": "https://opencode.ai/config.json",
  "provider": {
    "reva-studio": {
      "npm": "@ai-sdk/openai-compatible",
      "name": "REVA AI Studio",
      "options": {
        "baseURL": "https://aistudio.reva.edu.in/api/gateway/v1",
        "apiKey": "{env:REVA_STUDIO_KEY}"
      },
      "models": {
        "<MODEL_NAME>": {
          "name": "REVA class model",
          "limit": { "context": 60000, "output": 8192 }
        }
      }
    }
  }
}
```

Replace `<MODEL_NAME>` with the name from **Available models**, and set `limit` to what the gateway allows (below), so the tool compacts its history before the gateway has to refuse it. Then run `opencode` and pick the model with `/models`.

What the gateway accepts on `POST /chat/completions`: `tools` (function tools with a JSON schema), `tool_choice` (`none`, `auto`, `required` or one named function), `parallel_tool_calls`, the roles `system`, `developer` (read as system), `user`, `assistant` (with `tool_calls`) and `tool` (with `tool_call_id`), `content` as text or as a list of text, `image_url` (data URLs only) and `file` (PDF and Word) parts, `stream` and `stream_options.include_usage`, `max_tokens` and `max_completion_tokens`, `temperature` (0 to 2), `top_p`, `top_k`, `stop` (up to 16), `seed`, `response_format` (`text`, `json_object`, or `json_schema`, which vLLM enforces), `reasoning_effort` (`none` turns thinking off, any other level turns it on) and `n: 1`. Refused with a 400 that says what to send instead: `n` above 1, `logprobs` and `top_logprobs`, and image links. Accepted and not used: `presence_penalty`, `frequency_penalty`, `logit_bias`, `user` and other fields the gateway does not know. When the model thinks, the thinking comes back apart from the answer, as `reasoning_content` on the message or on each streamed delta, and never becomes part of a tool call.

`POST /completions` (plain text completion, for editor autocomplete) takes `model`, `prompt` (one text), `max_tokens`, `stream`, `stream_options`, `temperature`, `top_p`, `top_k`, `stop` and `seed`; `suffix`, `echo`, `logprobs`, `n` and `best_of` above 1 are refused. `POST /embeddings` serves the models in `[inference] embedding_models`.

**Thinking.** A reasoning model such as Qwen3.6 thinks before it answers, and its thinking counts against `max_tokens`, so a short limit can end with empty `content` and `finish_reason: length`. Send `"chat_template_kwargs": {"enable_thinking": false}` (the vLLM field; in the OpenAI Python library, `extra_body={"chat_template_kwargs": {"enable_thinking": False}}`) or the same flag at the top level, `"enable_thinking": false`, to answer without thinking; `true` asks for thinking. Only `enable_thinking` is passed to the model; other `chat_template_kwargs` are ignored. If both fields are sent and disagree, the gateway answers 400.

**Coding tools need a personal access key.** A lab token (what a notebook uses during a lab) that offers tools or sends tool messages gets a 403 with the code `tools_not_allowed_in_lab`, whatever the lab's AI help level; plain chat on a lab token works as before.

**MCP servers and skills need nothing else from the server.** They run inside the developer's tool: an MCP server's tools reach the gateway as ordinary function tools, and a skill as ordinary system and tool messages. They only make each request larger, which the limits below are sized for.

What an administrator sets:

- **The model server must have tool calling on.** In the **Cluster console, Serving**, the engine's **Tool calling** column must name a parser; choose it under **Tool calling** on the engine and apply the change. This starts vLLM with `--enable-auto-tool-choice --tool-call-parser hermes`. `hermes` is right for the Qwen family and most others; the parser depends on the model (`llama3_json` for Llama 3, `mistral` for Mistral). Until it is on, a request that offers tools gets a 400 with the code `tool_calling_not_enabled`, which names the two flags; requests without tools keep working.
- **Prompt and answer caps.** Requests with an access key use the **Playground prompt cap** and **Playground answer cap** on **Administration, Model gateway**. A coding tool sends its instructions and every tool definition with each request, often 10,000 to 30,000 tokens before the conversation starts, and more with MCP servers. With caps meant for a chat box it is refused with `prompt_over_cap`. Set the prompt cap to what the class can afford (for a model that reads 131,072 tokens, 60,000 to 100,000) and the answer cap to 4,096 or more. Tool definitions and tool results count as prompt tokens; the arguments of a tool call count as answer tokens. A conversation longer than the prompt cap, or than the model reads at once, loses its oldest exchanges whole (a user message with the reply, tool calls and tool results that followed it); system messages and the latest user message with everything after it always stay, and when those alone are too long the request is refused with `prompt_over_cap`, so the tool can compact its history. Token budgets, the per-person request limit and the queue apply as for any other request.
- **Requests per person at once** and the queue, on **Administration, Model gateway**. A coding tool sends more than one request at a time: a title for the session next to the first message, and more with subagents. A request past **Requests per person at once** waits in the queue behind that person's own earlier requests instead of being refused. Within each class, people with waiting requests take turns, one request each, so a tool with 20 requests waiting does not hold up someone with one; live class, graded work and tutor requests still go before access-key and playground requests. A request is refused with a 429 and a `Retry-After` only when that person already has **Requests waiting per person** waiting (`request_in_flight`), when **Requests waiting at once** are already waiting (`queue_full`, with the place it would have taken), or when it has waited **Longest queue wait** (`queue_timeout`). Keep **Longest queue wait** below the read timeout of every proxy in front of the studio (the rivo nginx file allows 300 seconds on `/api/chat/completions` and 1,800 on the model API) and below the clients' own limits: nothing is sent to a waiting client until its request starts. 240 seconds suits coding tools; 2 to 4 requests per person at once lets a tool's parallel calls run together.
- **Request bounds**, on **Administration, Features**, Model gateway: **Most tools in one API request** (256), **Most tool definition text in one API request** (1024 KiB) and **Most messages in one API request** (4096). A tool name is 1 to 128 letters, digits, underscores, hyphens and dots, which covers MCP names such as `mcp__server__tool`. A tool result is bounded only by the prompt cap and the model's context. One request body may be 16 MiB.
- **Wait for the first token**, on **Administration, Features**, Model gateway (`gateway.first_token_wait_seconds`, 60 to 1,740 seconds, 600 by default). A long prompt waits in the model server's queue before its first token when the engines are busy; the gateway gives up on it after this many seconds with `answer_interrupted`. Once text streams, 60 seconds without text ends the answer. Keep it below the proxy read timeout (1,800 seconds on the `aistudio` ingress), or the proxy closes the connection first. Keep 600 in production; raise it toward 1,200 only if long-prompt load tests still end with `the model server did not start the answer within 600 seconds`.
- **Engine stickiness.** The studio sends `X-User-Id` (a hash of the person's studio id) with every model request it makes for a person, so the router must run `--routing-logic session --session-key x-user-id`: each person then stays on one engine and reuses its KV cache, and people spread over all engines. If one engine takes every request while others sit idle, check the router's arguments first.
- **A proxy in front of the studio** must allow these requests: a body of a few MiB and an answer that streams for minutes. The cluster ingress (`deploy/k8s/ingress.yaml`) already does; the rivo nginx file gives `/v1/chat/completions`, `/v1/completions` and `/v1/messages` a 16 MiB body and a 30-minute read timeout.

Checks, with a key in `REVA_STUDIO_KEY` and a model name in `MODEL`:

```sh
curl -sS https://aistudio.reva.edu.in/api/gateway/v1/chat/completions \
  -H "Authorization: Bearer $REVA_STUDIO_KEY" -H "Content-Type: application/json" \
  -d '{"model":"'"$MODEL"'","messages":[{"role":"user","content":"What is in README.md? Use the tool."}],
       "tools":[{"type":"function","function":{"name":"read_file","description":"Reads a file.",
       "parameters":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}}}]}'
```

A working answer has `"finish_reason": "tool_calls"` and a `tool_calls` list with `read_file`. `tool_calling_not_enabled` means the engine's Tool calling is off; `prompt_over_cap` means the caps above are too small; 401 means the key is wrong or expired; 403 means the person lost `gateway.use`, or `tools_not_allowed_in_lab` that a lab token was used in place of an access key.

### 10.2 The Anthropic Messages API

The gateway also speaks the Anthropic Messages API, so tools and libraries made for Claude work with the same access key. Their base URL is the gateway address without `/v1`: `https://aistudio.reva.edu.in/api/gateway`. The key goes in `x-api-key`; `Authorization: Bearer` works too. `anthropic-version` and `anthropic-beta` are accepted and ignored. Claude Code and other tools built on the Anthropic SDK read `ANTHROPIC_BASE_URL`, `ANTHROPIC_API_KEY` and `ANTHROPIC_MODEL`; **AI, Access keys** shows them filled in.

Routes: `POST /v1/messages`, `POST /v1/messages/count_tokens` (an estimate, not metered) and `GET /v1/models` (one list in both the OpenAI and the Anthropic shape). A request on `/v1/messages` takes the same path as one on `/chat/completions`: the same caps, budgets, queue, per-person and per-key limits, metering to the key, lab-token rules (tools refused with a 403 `permission_error`) and first-token wait.

Accepted: `model`, `max_tokens`, `system` (text or text blocks), `messages` with `text`, `image` (base64 only), `document` (base64 PDF or Word, or a `text` or `content` source), `tool_use`, `tool_result` (with `is_error` and nested text, image and document blocks), `thinking` and `redacted_thinking` blocks (dropped from the history); `tools` with `input_schema`; `tool_choice` `auto`, `any`, `tool` and `none`, with `disable_parallel_tool_use`; `temperature`, `top_p`, `top_k`, `stop_sequences`, `stream`, `metadata` (ignored); `thinking` as `enabled` with `budget_tokens` (sent to vLLM as `thinking_token_budget`), `adaptive`, or `disabled`. Without `thinking` the model answers without thinking. Refused: image and document links and `file` sources, server tools (any tool with a `type` other than `custom`) and `mcp_servers`. Run MCP servers in the client instead.

Answers have `content` blocks `thinking` (with an empty `signature`), `text` and `tool_use` (with `input` parsed from the model's arguments), `stop_reason` `end_turn`, `max_tokens`, `stop_sequence` or `tool_use`, and `usage`. A stream sends `message_start`, `ping`, then `content_block_start`, `content_block_delta` (`text_delta`, `thinking_delta`, `input_json_delta`) and `content_block_stop` for each block, `message_delta` with the stop reason and the usage, and `message_stop`; a `ping` follows every 15 seconds of silence. `message_start` carries zero tokens; the counts are in `message_delta`. Errors have the shape `{"type":"error","error":{"type":"invalid_request_error","message":"..."}}`; the types are `authentication_error` (401), `permission_error` (403), `not_found_error` (404), `request_too_large` (413), `rate_limit_error` (429, with `Retry-After`), `overloaded_error` (503) and `api_error`.

A check, with a key in `REVA_STUDIO_KEY` and a model name in `MODEL`:

```sh
curl -sS https://aistudio.reva.edu.in/api/gateway/v1/messages \
  -H "x-api-key: $REVA_STUDIO_KEY" -H "anthropic-version: 2023-06-01" -H "Content-Type: application/json" \
  -d '{"model":"'"$MODEL"'","max_tokens":256,"messages":[{"role":"user","content":"Say hello."}]}'
```

A working answer has `"type": "message"` and a `text` block.

## 11. Settings and secrets

Sign-in and the cluster connections are set in the studio, under **Administration, Sign-in** and **Administration, Connections**, by an Admin. `studio.toml` keeps only what the server needs to start; anything it still names is used until a value is saved in the studio, which then wins. Each screen shows where every value comes from (**From studio.toml**, **Saved in the studio**, **Not set**).

### 11.1 Change sign-in

1. **Administration, Sign-in**. Enter the values from the Entra app registration and **Save draft**. A saved client secret is never shown again, only when and by whom it was set.
2. **Test sign-in**, then **Open the test sign-in in a new tab** and sign in with your own Microsoft account. The screen turns to **Passed** or says why it failed.
3. **Turn on**. It takes effect for the next sign-in; no restart.

If single sign-on breaks, sign in as the emergency administrator (the sign-in page offers **Administrator password sign-in**) and fix it the same way. The account's name and password file are in `[emergency_admin]`. Switching back to studio passwords is the same three steps with **Studio passwords** chosen.

### 11.2 Change a connection

1. **Administration, Connections**. Enter the address (the class model router and the researcher model router each have their own card) and paste a new token if it changed, then **Save**.
2. **Check connection** makes one harmless read and says, in one sentence, whether it worked.
3. **Save** first makes the same read as **Check connection** with the new address and token. If it fails, nothing is saved, the page says why, and the studio keeps the connection it had. If it works, the studio uses the new values at once, with no restart: the next request goes to the new address, and a request already running finishes on the old one. The audit log shows the save as `PUT /api/settings/connections/<name>` followed by `SWAP /api/settings/connections/<key>/in-use`.
4. Values kept in `studio.toml` or its token files are read when the service starts. After changing those files, run `systemctl --user restart studio-server.service`.

### 11.3 The key file

`[secret_store] key_file` (default `~/reva-studio/config/secret_store.key`) opens every secret saved in the studio. Never edit or regenerate it.

- `studio-backup` copies it into each archive as `config/secret_store.key`, checks before writing the archive that it opens every saved secret, and restores it into `--config-dir` next to `studio.toml`. A restore checks again after loading the database and fails with a plain message if the key does not open the secrets.
- When making a restored copy live (section 4.2), copy `secret_store.key` back with `studio.toml`. If the server stops with "the secret-store key ... does not open the secrets in the database", the key and the database come from different backups: put back the key from the same archive as the database.
- If the key is truly lost, the saved secrets cannot be recovered. Delete them (`DELETE FROM studio_secrets;` in `psql`), start the server (it writes a new key), and type the secrets in again on the two screens.

### 11.4 OneDrive import

People copy files and folders from their own OneDrive into their datasets. It uses the same Entra application as sign-in, so it works only while the studio signs people in with Microsoft (11.1).

1. Ask IT for the three changes in IT_HANDOVER 4.6: the `Files.Read` delegated permission, the redirect URI `<public_url>/api/datasets/onedrive/callback`, and admin consent.
2. Add an empty `[datasets.onedrive]` section under `[datasets]` in `studio.toml` and restart. A sign-in turned on or changed on **Administration, Sign-in** reaches OneDrive import at the next restart.

Check: on **Learn, Datasets**, **Connect OneDrive**, sign in with Microsoft and allow access. Back on the Datasets page the panel lists your OneDrive folders; **Copy to my datasets** on a small file shows **Copied**, and the file is a new private dataset.

- Each person's Microsoft permission (a refresh token) is kept sealed in the secret store as `datasets.onedrive.<user id>`. **Disconnect OneDrive** removes it. If Microsoft stops accepting it (password change, consent withdrawn, 90 days unused) the studio removes it and asks the person to connect again.
- A copy that fails says why on the Datasets page and leaves nothing behind. Copies count towards the person's storage and stop at the limit.
- Turn it off: remove `[datasets.onedrive]` and restart. Saved permissions stay sealed in `studio_secrets` until each person disconnects; their names all start with `datasets.onedrive.`.
- Pause it without a restart: turn off **People can import from OneDrive** on **Administration, Features** (11.5). Nobody can connect or start a copy, copies already running finish, and people already connected still see **Disconnect OneDrive** on the Datasets page.
### 11.5 Turn a feature on or off

`studio.toml` `[plugins] enabled` decides which features are available; **Administration, Features** decides whether each available one is on, and sets its rules. The screen wins for on and off; it cannot add a feature that `studio.toml` does not list. Changes apply at once, with no restart, and stay across restarts.

1. **Administration, Features**. Each card names the feature, says in one line what it does, and shows its switch and its rules. Access, Admin, People and What's new show **Always on**: the studio needs them to sign people in and manage them.
2. Change the switch or a rule and **Save**. The card lists what changed. Turning off a feature that still has work running (a booked GPU session, a fine-tuning run, a waiting background task) first shows that work and asks again. Running work is not stopped; waiting work waits until the feature is back on.
3. While a feature is off, people no longer see it in the menu and its pages say "This feature is turned off by your administrator."

Every change is in the audit log (`PUT /api/settings/features/<feature>`) and in the `studio_feature_changes` table with who, when, and the value before and after.

**If a feature was turned off by mistake**, turn it back on on the same screen and **Save**. Nothing was deleted while it was off; bookings, runs and background tasks that were waiting carry on.

If the screen itself cannot be reached (for example nobody who holds `settings.features` can sign in), set the switch in the database and restart. First look at what is saved:

```bash
psql -h /tmp -p 5432 -d reva_studio -c "SELECT name, value FROM studio_settings WHERE name LIKE 'features.%'"
```

Turn one back on (here `booking`), keeping its rules:

```bash
psql -h /tmp -p 5432 -d reva_studio -c "UPDATE studio_settings SET value = jsonb_set(value, '{on}', 'true') WHERE name = 'features.booking'"
```

Then restart so the server reads it:

```bash
systemctl --user restart studio-server.service
```

Use the feature's id, the name in `[plugins] enabled` (add-ons are `extensions`). Removing the row instead also turns the feature on, and puts its rules back to their defaults. Sign-in and the settings screens belong to the server and cannot be switched off, so the emergency administrator (11.1) can always reach **Administration, Features**.

### 11.6 Kaggle

People connect their own Kaggle account, import Kaggle datasets into their dataset library, and run a lab's notebook on their own free Kaggle GPU (about 30 hours a week per Kaggle account). There is no college Kaggle account and nothing to register.

1. Ask IT to allow outbound HTTPS from the host to `www.kaggle.com` and `storage.googleapis.com` (IT_HANDOVER 3.2 and 4.7). Check from the host:

```bash
curl -sS -m 10 -o /dev/null -w '%{http_code}\n' https://www.kaggle.com/api/v1/datasets/list
```

A `401` means Kaggle answered and only wants a key, which is right. A timeout means the host cannot reach Kaggle.

2. In `studio.toml`, add `"kaggle"` to `[plugins] enabled` (with `"datasets"` for import and `"notebooks"` for GPU runs) and, if you want a different limit on pulled output, a `[kaggle]` section with `max_output_mib`. Restart. The reference nginx site already lets `POST /api/kaggle/runs` carry a 24 MB notebook; a site copied before this release needs that `location` block too, or runs from browser labs fail with `413`.
3. On **Administration, Features**, the Kaggle card has one rule: **People can import datasets from Kaggle** (on by default). Who can run notebooks on their own Kaggle GPU is set on **Role permissions**: give or remove **Run notebooks on their own Kaggle GPU quota** for each role.

Check: on **Learn, Datasets**, **Import from Kaggle**, paste a `kaggle.json`, **Connect Kaggle**, search for `iris` and **Import** a small dataset. It shows **Imported** and appears under **Mine**. On a lab's notebook page, **Run on Kaggle GPU** lists the import; tick the confirmation and run. **Open on Kaggle** opens the run; when it shows **Finished**, **Pull output** puts the files in `kaggle-output/version-<n>/` in the notebook's folder.

- What people see when it fails: a dataset whose rules or licence must be accepted on kaggle.com says so, with the fix; a dataset larger than their storage left is refused before download; an unreachable Kaggle says to try again later. A failed import leaves nothing behind.
- Each key is sealed as `kaggle.key.<user id>` in `studio_secrets`. **Disconnect Kaggle** removes it. Kaggle keys do not expire, so a person who suspects theirs leaked makes a new token on kaggle.com and connects again.
- Turn it off: switch Kaggle off on **Administration, Features**, or remove `"kaggle"` from `[plugins] enabled` and restart. Saved keys stay sealed until each person disconnects; their names all start with `kaggle.key.`.

### 11.7 Insights

**Insights** shows management how the studio is used: active people, top users, students' labs and grades, faculty and researchers' use, and AI requests per model, over chosen dates and filtered by role, batch, programme and model. No page shows chat contents.

- Turn it on: add `"insights"` to `[plugins] enabled` and restart. Give managers the **Management** role on **Access**: it holds `insights.view`, which shows people by pseudonym (`P-` and ten characters). Only `insights.view_people`, which admins hold, shows names and emails.
- The pages read rollup tables (`insights_*`), never the raw tables. A job, `insights.refresh`, rebuilds them every 15 minutes. The first visit to the page starts it. The first run fills the last 400 days, and later runs redo the last 7. **Figures as of** at the top of the page says when it last ran; if that is more than 30 minutes old, look for `insights.refresh` in `journalctl --user -u studio-server`.
- Each Monday the refresh queues `insights.summarise`, which asks `Qwen3.8-27B-FP8` on the researcher tier for a summary of the week before. It sends only totals for the week and the week before, by model, lab title and programme: no names, ids, prompts or chat text. If the router is down the job fails and retries; the other pages are not affected.
- AI usage is read from the gateway's records (`origin = 'studio'` in `insights_ai_daily`). A Langfuse source would add its own rows with another origin.
- Turn it off: remove `"insights"` from `[plugins] enabled` and restart. The rollup tables stay until migration 0056 is rolled back.

### 11.8 Langfuse

Model-call traces go to a Langfuse on the MiPhi cluster. Installing, upgrading, backing it up and rolling it back, and the IT and MiPhi checklist, are in [deploy/langfuse/README.md](../deploy/langfuse/README.md). Sending is switched on and off, sampled, and stripped of prompt and answer text on **Administration, Settings, Connections, Langfuse**, without a restart. If Langfuse is down the studio drops traces and counts them in `studio_langfuse_dropped_total`; chat is never slowed or failed by it.

### 11.9 Trial runs of labs

Faculty and administrators can try a lab before assigning it: **Try this lab** on a library lab page needs `labs.edit_library`, and on a lab version it needs the lab lead's right (`labs.author` on that lab).

- The notebook opens through the notebooks plugin like a student's lab, at `/notebooks/<trial id>`, for one day. Only the files students get are copied, to `trials/<trial id>/files/` in the file store; `solution.ipynb` and `checks.py` are read from the lab and never copied there.
- The checks run as the job `labs.run_trial` on the same runner as grading. With `grading` off in `[plugins] enabled`, a trial still opens its notebook and says the hidden checks could not run. If the grader cannot start a container, the trial stops with that reason; press **Try again**.
- Trials live only in `labs_trials`. They write nothing to `grading_*`, `labs_assignments` or submitted notebook versions, so grades, insights and batch reports never count them. Faculty's own session-end notebook versions of a trial stay in their notebook history.
- Old trial files are not removed yet. To free space, delete `trials/` folders older than a day from the file store; the rows in `labs_trials` stay as the record of who tried what.

### 11.10 The notebook page and the machine picker

Notebooks in the browser look like a studio page that runs code. JupyterLab's menu bar, launcher, left icon strip, status bar and toolbar are hidden. Cells are cards with a run button in the gutter, and a small toolbar appears on hover with **Move cell up**, **Move cell down** and **Delete cell**. The studio header above the notebook shows the machine, whether Python is ready, and **Saved 10 s ago** (JupyterLab autosaves every 30 seconds). Below it, the studio's own toolbar drives JupyterLab: **Run cell**, **Run all**, **Interrupt**, **Restart**, **+ Code**, **+ Text**, **Save**, **Download .ipynb**, **Download .py** and **Shortcuts**. Python starts by itself, so students never see **Select Kernel**.

The release builds this into JupyterLite. `deploy/rivo/build-release.sh` builds the extension in `deploy/rivo/jupyterlite/reva-theme` (Node and `jupyterlab~=4.4.10` are needed at build time only). It then passes `deploy/rivo/jupyterlite/overrides.json` and `jupyter-lite.json` to `jupyter lite build`. The studio has no dark mode, so the notebook stays light.

- **Check:** open a browser lab and press **Start**. The page says **Starting Python in your browser…**, then **Python is ready**. The notebook shows no JupyterLab chrome and no dialog.
- **Machine:** the **Machine** button opens **Change machine**. It lists:
  - **CPU (runs in your browser)**;
  - **CPU server**, with the lab version's memory;
  - one **GPU** entry for each kind of bookable student share in `booking_slices`, with its GPU memory and **Free now** or **Busy**.

  Each machine that can't be used says why: the lab is browser-only or CPU-server-only, GPU and server notebooks aren't set up yet, the lab isn't one the student was assigned, GPU time is off, today's minutes are used, or every share is busy. The browser remembers the choice for each lab. The lab's own setting wins: only labs set to **Students choose** (runtime `either`) take a choice, and the server checks it again on **Start** (409 `machine_closed` with the reason).
- **GPU minutes:** a GPU start sends `gpu_gb` with the share size to JupyterHub in the server options and records the minutes in `notebooks_gpu_sessions`. A CPU server records none. The allowance is **GPU minutes a day for each student** (Administration, Features, Notebooks; 30 by default; 0 turns GPU time off), and it resets at midnight India time.
- **Hub:** until `[notebooks]` names a JupyterHub, both server machines say **GPU and server notebooks aren't set up yet**. This is the state on rivo today. The JupyterHub on rivo is CPU-only Docker, so it ignores `gpu_gb` until its spawner can attach a GPU.
- **Lab panel:** the panel on the right shows the lab's objective and steps (from the library manifest, or the lab summary), the due date and points, and the latest grading result. The result refreshes every 5 seconds while a submission is being graded. **Submit my work** saves the notebook and sends it to grading. **Upload a file instead** opens the old upload page.
- **Datasets:** the Datasets tab lists every file under `datasets/` with **Copy path** and, for CSV files, a preview of the first rows. It reads the same listing JupyterLite uses, so it shows exactly what the notebook can open.
- **Contents:** the Contents tab lists the headings in text cells. Pressing one scrolls to its cell.
- **Ask AI:** **Explain this error** and **Hint** appear under a cell that stopped with an error. They send that cell's code and its traceback, and nothing else, to `POST /api/chat/completions` with the first class model. That route adds tutor mode and charges the student's chat budget, so a used budget or a strict tutor batch behaves as in Chat. The notebook never holds `checks.py` or `solution.ipynb`, so neither can be sent.

## 12. Contacts

Keep this list current. Router, Prometheus, the Rancher service account and the GPU cluster: MiPhi. The host, disk, network and sign-in provider: REVA IT. Add names and numbers here.

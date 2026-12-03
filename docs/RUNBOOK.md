# REVA AI Studio: operations runbook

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
curl -sS -m 10 -o /dev/null -w '%{http_code}\n' https://gpu.reva.edu.in/api/gateway/v1/models
journalctl --user -u studio-server.service -n 100 --no-pager | grep -i -E 'router|gateway|inference'
```

A 200 means the router is up and the problem is on our side (go to section 1). A timeout, a connection error or a 5xx means the router or the network path to it is down.

**Action:** the router belongs to MiPhi. Tell them it is down and quote the status code. Nothing needs restarting on this host. If the status is 401 or 403, the router key has been rotated or revoked; ask MiPhi for a new key, put it in the secret file named in `studio.toml` (mode 0600), and run `systemctl --user restart studio-server.service`.

### 2.2 Prometheus is down, or its token has expired

**People see:** the admin monitoring page shows GPU figures as unavailable or out of date. Booking and teaching are not affected.

**Check:** the address and token file are in the `[metrics]` section of `~/reva-studio/config/studio.toml`.

```bash
grep -A3 '^\[metrics\]' ~/reva-studio/config/studio.toml
curl -sS -m 10 -o /dev/null -w '%{http_code}\n' -H "Authorization: Bearer $(cat TOKEN_FILE)" "ENDPOINT/api/v1/query?query=up"
```

Replace `TOKEN_FILE` and `ENDPOINT` with the two values from the file. 200 means Prometheus answers. 401 or 403 means the token expired. A timeout or 5xx means Prometheus is down.

**Action:** for an expired token, ask MiPhi for a new one, write it to the token file (mode 0600), and run `systemctl --user restart studio-server.service`. If Prometheus is down, ask MiPhi to restart it. Alerts that depend on it stay quiet until it returns, so check the cluster by other means meanwhile.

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
| `ghcr.io/ayeed-xec/reva-gpu-session` | `[booking.sessions] image` | Cluster, namespace `reva-sessions` | `start-session` starts JupyterLab on port 8888. The studio does not open a route to it yet; see `docs/OPEN_QUESTIONS.md`. |
| `ghcr.io/ayeed-xec/reva-trainer` | `[finetune] trainer_image` | Cluster, namespace `reva-finetune` | `python -m reva_train` runs a LoRA or QLoRA fine-tune. See the trainer notes below. |
| `ghcr.io/ayeed-xec/reva-helper` | `[clusterops.serving] helper_image` | Cluster, namespace `reva-inference` | Has the Hugging Face `hf` command, `sh` and `du`. Downloads models and reports folder sizes. |
| `ghcr.io/ayeed-xec/reva-pytorch` | `[queue] images` | Cluster, namespace `reva-finetune` | The official PyTorch image with a non-root user added; the queue starts every job with `runAsNonRoot`, which the official image alone fails. |

Change the tag in `studio.toml` to the tag you published, then restart `studio-server`. Every image runs as a numeric non-root user (10001, or 65534 for the grader).

### 8.1 How the cluster pulls them

The studio host pulls the grader image with Docker. If the package is private, log in once as the deploy user with a GitHub token that has only the `read:packages` scope: `docker login ghcr.io`.

The cluster pulls the other four. If the packages are public, nothing more is needed. If they are private, create an image pull secret from the same kind of token in each namespace that runs an image (`reva-sessions`, `reva-finetune`, `reva-inference`) and attach it to that namespace's default service account:

```bash
kubectl create secret docker-registry ghcr-pull --namespace reva-finetune --docker-server=ghcr.io --docker-username=USER --docker-password=TOKEN
kubectl patch serviceaccount default --namespace reva-finetune --patch '{"imagePullSecrets":[{"name":"ghcr-pull"}]}'
```

Repeat for the other two namespaces. The studio's pods set no `imagePullSecrets` of their own, so the service account is how the secret reaches them. A pod stuck in `ImagePullBackOff` almost always means this secret is missing or its token has expired.

### 8.2 Things to know

- The helper pod has no security settings of its own, so it runs as user 10001. The `data_dir` on each GPU server must be writable by that user, or model downloads fail with a permission error.
- A Hugging Face token kept in the cluster secret named in the download form must hold the key `HF_TOKEN`; the helper reads it from the environment.
- The trainer reads datasets from `/data/datasets/<dataset>` (a `train.jsonl` file or a folder holding one, one JSON object with a `text` field per line) and base models from `/data/models/<name>` before falling back to downloading from Hugging Face. The studio mounts no volumes into the trainer yet, so unless the cluster adds them, adapters written under `/artefacts/finetune` vanish when the pod ends. This is open question 2 in `docs/OPEN_QUESTIONS.md`.

## 9. Contacts

Keep this list current. Router, Prometheus, the Rancher service account and the GPU cluster: MiPhi. The host, disk, network and sign-in provider: REVA IT. Add names and numbers here.

## 10. Settings and secrets

Sign-in and the cluster connections are set in the studio, under **Administration, Sign-in** and **Administration, Connections**, by an Admin. `studio.toml` keeps only what the server needs to start; anything it still names is used until a value is saved in the studio, which then wins. Each screen shows where every value comes from (**From studio.toml**, **Saved in the studio**, **Not set**).

### 10.1 Change sign-in

1. **Administration, Sign-in**. Enter the values from the Entra app registration and **Save draft**. A saved client secret is never shown again, only when and by whom it was set.
2. **Test sign-in**, then **Open the test sign-in in a new tab** and sign in with your own Microsoft account. The screen turns to **Passed** or says why it failed.
3. **Turn on**. It takes effect for the next sign-in; no restart.

If single sign-on breaks, sign in as the emergency administrator (the sign-in page offers **Emergency administrator sign-in**) and fix it the same way. The account's name and password file are in `[emergency_admin]`. Switching back to studio passwords is the same three steps with **Studio passwords** chosen.

### 10.2 Change a connection

1. **Administration, Connections**. Enter the address and paste a new token if it changed, then **Save**.
2. **Check connection** makes one harmless read and says, in one sentence, whether it worked.
3. A saved connection is used after a restart. **Restart the studio** on the same page restarts the service (about a minute; nobody is signed out). From a shell, `systemctl --user restart studio-server.service` does the same.

### 10.3 The key file

`[secret_store] key_file` (default `~/reva-studio/config/secret_store.key`) opens every secret saved in the studio. Never edit or regenerate it.

- `studio-backup` copies it into each archive as `config/secret_store.key`, checks before writing the archive that it opens every saved secret, and restores it into `--config-dir` next to `studio.toml`. A restore checks again after loading the database and fails with a plain message if the key does not open the secrets.
- When making a restored copy live (section 4.2), copy `secret_store.key` back with `studio.toml`. If the server stops with "the secret-store key ... does not open the secrets in the database", the key and the database come from different backups: put back the key from the same archive as the database.
- If the key is truly lost, the saved secrets cannot be recovered. Delete them (`DELETE FROM studio_secrets;` in `psql`), start the server (it writes a new key), and type the secrets in again on the two screens.

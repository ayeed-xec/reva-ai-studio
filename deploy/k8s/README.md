# REVA AI Studio on the REVA cluster

Runs `studio-server` and `web/dist` in namespace `reva-studio`, with Postgres 16 on Longhorn and ingress `aistudio` for `aistudio.reva.edu.in`. TLS terminates upstream, so the ingress has no TLS block. Studio reaches Rancher privately at `https://rancher-internal.cattle-system.svc`.

## Build

Run the **Studio image** workflow with a tag. Do not push a `v*` tag: that starts the old rivo deploy. To roll a new image out to the cluster, follow [`docs/DEPLOY.md`](../../docs/DEPLOY.md). It publishes `ghcr.io/ayeed-xec/reva-ai-studio:<tag>`, and a tag is never pushed twice. To build locally:

```bash
docker build --platform linux/amd64 -f deploy/k8s/Dockerfile -t reva-ai-studio:local .
```

Set `newTag` in `kustomization.yaml` to the published tag. If the GHCR package is private, add an image pull secret to the Deployment.

## Configure

`studio.toml` is the working configuration. In your own copy, outside Git, replace `first.admin@example.org` with the first administrator's email (two places). Secret files are keys of the `studio-server` Secret, mounted at `/var/run/reva-studio/`; `secrets.example.yaml` lists them. Data is under `/var/lib/reva-studio` on PVC `studio-data`.

Server and GPU notebooks need a JupyterHub on a second host name (`docs/NOTEBOOKS_IN_CLUSTER.md`). Until then labs open in the browser notebook, which the image includes.

## GPU import

Settings → GPU and planning → Import from cluster reads the nodes (`GET /api/v1/nodes`): GPU count from `nvidia.com/gpu` capacity, model and memory from the NVIDIA GPU feature discovery labels `nvidia.com/gpu.product` and `nvidia.com/gpu.memory` (MiB). The admin reviews new, changed and missing GPUs before anything is saved; imported GPUs start unassigned and the admin chooses their role.

By default the server uses its own service account: `studio-server-rbac.yaml` creates the `studio-server` ServiceAccount and a ClusterRole that may only get and list nodes. Without it the page says the cluster refused (HTTP 403).

To read through Rancher instead, add to `studio.toml`:

```toml
[gpu_import]
api_url = "https://rancher-internal.cattle-system.svc/k8s/clusters/local"
token_file = "/var/run/reva-studio/gpu_import_token"
```

`gpu_import_token` is a key of the `studio-server` Secret holding a Rancher API token that can read nodes of that cluster. The token is read from the file on each import; it is never stored in the database or logged. `ca_file` is optional; the `rancher-ca` bundle is already trusted.

## Grading

Submissions are graded by the `grader` Deployment. Each pod grades one notebook at a time, has no network access and no secrets, and kills every process and empties `/tmp` before the next one. Add replicas to grade more at once. The network policy needs a CNI that enforces it.

## Storage

Postgres and `studio-data` use the `longhorn-retain` StorageClass (2 replicas, reclaim Retain), so deleting a PVC keeps its volume. The `studio-backup` CronJob writes an archive every night at 02:30 India time to `/var/lib/reva-studio/backups` and keeps 14. Copy archives off the cluster as well: they share a volume with the data. The optional component in [`backup-offsite`](backup-offsite/README.md) makes the job do that copy itself, to an NFS export or another claim. The portal page **Administration > Backups** shows whether each night's backup ran.

## Secrets

Never commit real values. Copy `secret_store.key` from the old host unchanged, or saved settings cannot be decrypted. `rancher-ca` holds the CA of `rancher-internal`; an init container adds it to the system bundle.

## Move from the old host

1. Apply everything except the ingress, with `studio-server` at zero replicas, and wait for `postgres-0`.
2. Stop the old server so nothing more is written, then take a last backup there with `studio-backup backup`.
3. Start a pod labelled `app: studio-restore` from the studio image with `studio-data` mounted, copy the archive in and run:
   ```bash
   /opt/reva-studio/bin/studio-backup restore --archive studio.tar --database-url "$(cat /var/run/reva-studio/database_url)" --blobs /var/lib/reva-studio/blobs
   /opt/reva-studio/bin/studio-backup verify --archive studio.tar --database-url "$(cat /var/run/reva-studio/database_url)"
   ```
4. The archive does not hold `datasets`. Copy that folder to `/var/lib/reva-studio/datasets` with `tar`, and compare checksums.
5. Scale `studio-server` to 1, port-forward to it and check it. Then apply the ingress.

## Roll back

Everything runs in the cluster behind `aistudio.reva.edu.in`, including the browser notebooks, which `studio-server` serves from `/opt/reva-studio/jupyterlite` (built from `deploy/jupyterlite`). To roll back a bad release, scale `studio-server` to 0, restore the last archive with `studio-backup restore` as in step 3, and scale it back to 1. Anything written after that archive is not in it.

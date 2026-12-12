# REVA AI Studio on the REVA cluster

Runs `studio-server` and `web/dist` in namespace `reva-studio`, with Postgres 16 on Longhorn and ingress `aistudio` for `aistudio.reva.edu.in`. TLS terminates upstream, so the ingress has no TLS block. Studio reaches Rancher privately at `https://rancher-internal.cattle-system.svc`.

## Build

Push a `v*` tag, or run the **Studio image** workflow with a tag. It publishes `ghcr.io/ayeed-xec/reva-ai-studio:<tag>`, and a tag is never pushed twice. To build locally:

```bash
docker build --platform linux/amd64 -f deploy/k8s/Dockerfile -t reva-ai-studio:local .
```

Set `newTag` in `kustomization.yaml` to the published tag. If the GHCR package is private, add an image pull secret to the Deployment.

## Configure

`studio.toml` is based on `deploy/rivo/studio.toml.example`. Before you apply, copy into it every section that differs in rivo's live `~/reva-studio/config/studio.toml` (identity, inference, booking, finetune, datasets and so on). Keep the paths used here:

- secret files are under `/var/run/reva-studio/`: `database_url`, `secret_store.key`, `emergency_admin_password`, `router_token`, `cluster_token`
- data is under `/var/lib/reva-studio`, on PVC `studio-data`
- `[compute]` and `[clusterops]` point at `https://rancher-internal.cattle-system.svc`

The image has no JupyterLite assets and no Docker. So browser notebooks (`[notebooks]`) and `[grading] adapter = "docker"` do not work in the cluster yet. Remove those sections or point them elsewhere.

## Storage

Postgres and `studio-data` use the `longhorn-retain` StorageClass (2 replicas, reclaim Retain) defined in `storageclass.yaml`, so deleting a PVC keeps the Longhorn volume. Delete a released volume in Longhorn yourself once it is no longer needed.

## Secrets

`secrets.example.yaml` shows the shape. Never commit real values.

```bash
kubectl -n reva-studio create secret generic postgres --from-literal=password="$PGPASS"
kubectl -n reva-studio create secret generic studio-server \
  --from-literal=database_url="postgres://studio:$PGPASS@postgres.reva-studio.svc:5432/studio" \
  --from-file=secret_store.key=./secret_store.key \
  --from-file=emergency_admin_password=./emergency_admin_password \
  --from-file=router_token=./router_token
kubectl -n reva-studio create secret generic rancher-token --from-file=token=./cluster_token
kubectl -n cattle-system get secret tls-rancher-internal-ca -o jsonpath='{.data.tls\.crt}' | base64 -d > rancher-ca.crt
kubectl -n reva-studio create secret generic rancher-ca --from-file=ca.crt=rancher-ca.crt
```

Copy `secret_store.key` from rivo unchanged, or stored connection secrets cannot be decrypted.

An init container adds the Rancher CA to the system bundle, and `SSL_CERT_FILE` points the server at the result. The HTTP client now trusts native roots, so TLS verification stays on.

## Apply

The `aistudio` ingress replaces the temporary one that proxies to rivo (same name and namespace). The Rancher `rancher-vip` ingress is not touched.

```bash
kubectl kustomize deploy/k8s
kubectl apply -k deploy/k8s
kubectl -n reva-studio rollout status deploy/studio-server
```

## Migrate the database from rivo

1. Stop Studio on rivo so that nothing writes to the database: `systemctl --user stop studio-server`.
2. On rivo, dump the database from the `studio-pg` Postgres under `~/reva-studio`. Use the socket or port from `studio-pg.service`:
   ```bash
   pg_dump --format=custom --no-owner --no-acl -d studio > studio.dump
   ```
3. Restore it into the cluster while studio-server is scaled to zero:
   ```bash
   kubectl -n reva-studio scale deploy/studio-server --replicas=0
   kubectl -n reva-studio cp studio.dump postgres-0:/tmp/studio.dump
   kubectl -n reva-studio exec postgres-0 -- pg_restore --clean --if-exists --no-owner --role=studio -U studio -d studio /tmp/studio.dump
   kubectl -n reva-studio scale deploy/studio-server --replicas=1
   ```
4. Copy blobs from `~/reva-studio/data/blobs` to `/var/lib/reva-studio/blobs`, with `kubectl cp` into the studio-server pod.

## Roll back

Re-apply the temporary `aistudio` ingress that proxies to rivo, and run `systemctl --user start studio-server` on rivo. The migration leaves the rivo database untouched, but anything written in the cluster after the cut-over is not in it.

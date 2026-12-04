# Langfuse on the MiPhi cluster

REVA AI Studio sends one trace for every model call (chat, playground, labs, access keys and embeddings) to a Langfuse that runs on the MiPhi cluster, so that prompts and answers stay on campus. This folder holds what the operator needs to run it. Nothing here is applied by the studio or by CI: the operator applies it after IT and MiPhi approve.

| File | What it is |
|---|---|
| `values.yaml` | Helm values for the official `langfuse/langfuse` chart, version **2.3.2** (Langfuse 4.88.0) |
| `README.md` | This runbook and the IT and MiPhi checklist |

What the chart runs, all in namespace `reva-observability`, release name `langfuse`:

| Part | What it is | Storage (`longhorn`) | Requests / limits |
|---|---|---|---|
| `langfuse-web` | UI and the ingestion API, behind `https://langfuse.gpu.reva.edu.in` | none | 0.5 CPU, 1 GiB / 2 CPU, 2 GiB |
| `langfuse-worker` | Writes traces into ClickHouse | none | 0.5 CPU, 1 GiB / 2 CPU, 2 GiB |
| `langfuse-postgresql` | PostgreSQL 18: users, projects, keys | 20 GiB | 0.25 CPU, 512 MiB / 1 CPU, 2 GiB |
| `langfuse-redis` | Valkey 8 (Redis protocol): queues | 4 GiB | 0.1 CPU, 256 MiB / 0.5 CPU, 1 GiB |
| ClickHouse (`ClickHouseCluster langfuse`) | Traces and observations | 100 GiB | 1 CPU, 2 GiB / 2 CPU, 4 GiB |
| ClickHouse Keeper (`KeeperCluster langfuse`) | ClickHouse coordination, one replica | 5 GiB | 0.1 CPU, 256 MiB / 0.5 CPU, 1 GiB |
| `langfuse-s3-all-in-one` | SeaweedFS, the S3 store for raw events and media | 50 GiB | 0.25 CPU, 512 MiB / 1 CPU, 2 GiB |

Chart 2.x replaced the MinIO and Bitnami images of chart 1.x with SeaweedFS (S3-compatible, same role as MinIO), Valkey and the ClickHouse operator. Chart 1.x still pulls frozen `bitnamilegacy` images and cannot be upgraded to 2.x in place, so we start on 2.x.

No part asks for a GPU, and every Langfuse, PostgreSQL and ClickHouse pod refuses nodes labelled `nvidia.com/gpu.present=true`.

## 1. IT and MiPhi checklist

Tick each before installing.

- [ ] **DNS**: `langfuse.gpu.reva.edu.in` resolves to the cluster's ingress, the same address as `gpu.reva.edu.in` (REVA IT).
- [ ] **TLS**: a certificate and key for `langfuse.gpu.reva.edu.in` (a `*.gpu.reva.edu.in` wildcard also works). It goes into the Secret `langfuse-tls` (step 2.3).
- [ ] **Who reaches it**: port 443 from the studio host (`rivo.race.reva.edu.in` today) for ingestion, and from the admin staff network for the UI. It should not be reachable from the internet. If the ingress is public, MiPhi adds `nginx.ingress.kubernetes.io/whitelist-source-range` with the campus ranges to `langfuse.ingress.annotations` in `values.yaml`.
- [ ] **Storage class** `longhorn` has room for 179 GiB of claims (20 + 4 + 100 + 5 + 50), which is about 540 GiB of disk at Longhorn's default three replicas.
- [ ] **CPU and memory** on non-GPU nodes: about 2.7 CPU and 5.5 GiB requested, up to 9.5 CPU and 14 GiB at the limits.
- [ ] **Cluster versions**: Kubernetes 1.28 or newer; Helm 3.17 or newer on the operator's machine.
- [ ] **Cluster-wide installs** (once per cluster, needs cluster-admin): cert-manager v1.20.2 (skip if present) and the ClickHouse operator 0.0.8. The operator is marked alpha by ClickHouse; MiPhi should agree to run it. The Langfuse chart also creates one ClusterRole and binding for SeaweedFS (`langfuse-s3-rw-cr`).
- [ ] **Image pulls** from the cluster: `docker.langfuse.com` (Langfuse web and worker), `docker.io` (`postgres:18`, `valkey/valkey:8.0`, `clickhouse/clickhouse-server` and `clickhouse/clickhouse-keeper` 26.8.36.3, `chrislusf/seaweedfs:4.23`), `quay.io` (cert-manager) and `ghcr.io` (ClickHouse operator). If the cluster pulls through a mirror, set `global.imageRegistry` in `values.yaml`.
- [ ] **No other egress**: with `telemetryEnabled: false` Langfuse sends nothing to langfuse.com; nothing else needs to leave the cluster after the images are pulled.
- [ ] **Data**: with **Capture prompts and answers** on (the default), Langfuse keeps the text of every prompt and answer, and the studio's own promise that it stores no chat text no longer covers Langfuse. Traces carry the studio's user id (a random UUID), the role and the batch name, never an e-mail address or a person's name. Who may sign in to Langfuse is decided by the Langfuse admin; sign-up is off.

## 2. Install

Run from a machine with `kubectl` and `helm` pointed at the MiPhi cluster, in a checkout of this repository.

### 2.1 Cluster prerequisites (once per cluster)

```bash
helm install cert-manager oci://quay.io/jetstack/charts/cert-manager \
  --version v1.20.2 --namespace cert-manager --create-namespace --set crds.enabled=true
kubectl wait --for=condition=Established crd/certificates.cert-manager.io crd/issuers.cert-manager.io --timeout=120s
```

```bash
helm install clickhouse-operator oci://ghcr.io/clickhouse/clickhouse-operator-helm \
  --version 0.0.8 --namespace clickhouse-operator --create-namespace
kubectl wait --for=condition=Established crd/clickhouseclusters.clickhouse.com crd/keeperclusters.clickhouse.com --timeout=120s
```

### 2.2 Namespace and secrets

Every secret is made here, on the cluster, and never written to the repository. Losing `salt` or `encryption-key` makes stored keys and encrypted settings unreadable, so copy the two Secrets into the college password vault right after creating them (step 5.3).

```bash
kubectl create namespace reva-observability
```

```bash
kubectl -n reva-observability create secret generic reva-langfuse-app \
  --from-literal=salt="$(openssl rand -base64 32)" \
  --from-literal=encryption-key="$(openssl rand -hex 32)" \
  --from-literal=nextauth-secret="$(openssl rand -base64 32)"
```

The project keys are the pair the studio signs in with; the admin account is the first and only Langfuse login until that admin invites others. Replace the e-mail address with the Langfuse administrator's.

```bash
kubectl -n reva-observability create secret generic reva-langfuse-init \
  --from-literal=project-public-key="pk-lf-$(openssl rand -hex 16)" \
  --from-literal=project-secret-key="sk-lf-$(openssl rand -hex 16)" \
  --from-literal=admin-email='langfuse-admin@reva.edu.in' \
  --from-literal=admin-password="$(openssl rand -base64 24)"
```

The passwords of PostgreSQL, Valkey, ClickHouse and SeaweedFS are generated by the chart on first install into `langfuse-postgresql-auth`, `langfuse-redis-auth`, `langfuse-clickhouse-auth` and `langfuse-s3-auth`. They are kept when the release is uninstalled.

### 2.3 TLS

```bash
kubectl -n reva-observability create secret tls langfuse-tls --cert=langfuse.crt --key=langfuse.key
```

### 2.4 Install the chart

```bash
helm repo add langfuse https://langfuse.github.io/langfuse-k8s
helm repo update langfuse
helm upgrade --install langfuse langfuse/langfuse --version 2.3.2 \
  --namespace reva-observability -f deploy/langfuse/values.yaml --wait --timeout 20m
```

### 2.5 Check it

```bash
kubectl -n reva-observability get pods,pvc,ingress
curl -sS https://langfuse.gpu.reva.edu.in/api/public/health
```

All pods are `Running`, all claims `Bound`, and health answers `{"status":"OK"...}`. Then check the project keys work, and that sign-up is refused:

```bash
PK=$(kubectl -n reva-observability get secret reva-langfuse-init -o jsonpath='{.data.project-public-key}' | base64 -d)
SK=$(kubectl -n reva-observability get secret reva-langfuse-init -o jsonpath='{.data.project-secret-key}' | base64 -d)
curl -sS -u "$PK:$SK" https://langfuse.gpu.reva.edu.in/api/public/projects
```

It lists the project `REVA AI Studio`. Opening `https://langfuse.gpu.reva.edu.in/auth/sign-up` in a browser shows that sign-up is disabled. Sign in with the admin e-mail and the `admin-password` from `reva-langfuse-init`, and change the password.

### 2.6 Connect the studio

On the studio host, as the deploy user, put the secret key in a file only that user can read:

```bash
install -m 0600 /dev/null "$HOME/reva-studio/secrets/langfuse_secret_key"
```

Paste the `sk-lf-...` value into that file, then add to `studio.toml`:

```toml
[telemetry.langfuse]
enabled = true
host = "https://langfuse.gpu.reva.edu.in"
public_key = "pk-lf-..."
secret_key_file = "/home/<deploy user>/reva-studio/secrets/langfuse_secret_key"
sample_rate = 1.0
capture_content = true
```

Restart with `systemctl --user restart studio-server.service`. Ask one question in **Chat**; within a minute it shows under **Tracing** in Langfuse with the user id, role, batch, model, tier, tokens and timings. `studio_langfuse_dropped_total` on the studio's metrics port counts traces that could not be sent; it should stay at 0.

Instead of the file, an administrator can set the same values under **Admin → Settings → Connections → Langfuse**: paste the address, the public key and the secret key, press **Save**, then **Check connection**. Values saved there apply at once, without a restart, and win over `[telemetry.langfuse]`. The card also turns sending off, lowers the share of calls sent, and turns off keeping prompt and answer text.

The admin can turn sending off, change the sample rate, or stop sending prompt and answer text on **Administration, Settings, Connections, Langfuse**, without a restart.

## 3. Upgrade

1. Take a backup (section 5) and note the current revision: `helm -n reva-observability history langfuse`.
2. Read the chart's release notes between the pinned version and the new one: <https://github.com/langfuse/langfuse-k8s/releases>.
3. Change the version in this file and in the command below in one pull request, then:

```bash
helm repo update langfuse
helm upgrade langfuse langfuse/langfuse --version <new version> \
  --namespace reva-observability -f deploy/langfuse/values.yaml --wait --timeout 20m
```

4. Repeat the checks in 2.5. Langfuse migrates PostgreSQL and ClickHouse when it starts; the web pod is not ready until that finishes.

Upgrade the ClickHouse operator separately, and only when the chart's prerequisites name a newer version:

```bash
helm upgrade clickhouse-operator oci://ghcr.io/clickhouse/clickhouse-operator-helm \
  --version <operator version> --namespace clickhouse-operator
```

## 4. Roll back

If an upgrade fails or misbehaves, first stop the studio from waiting on it: on **Administration, Settings, Connections, Langfuse**, switch sending off. The studio never slows down or fails a request because Langfuse is down, but turning it off keeps the drop counter quiet.

```bash
helm -n reva-observability history langfuse
helm -n reva-observability rollback langfuse <previous revision> --wait --timeout 20m
```

If the newer version already migrated the databases, the older version may refuse to start. Then restore PostgreSQL and the ClickHouse volumes from the backup taken in step 3.1 (section 5.4) and roll back again. Traces sent between the backup and the restore are lost; the studio's own usage records are not affected.

## 5. Backup

### 5.1 PostgreSQL (users, projects, keys, settings)

```bash
kubectl -n reva-observability exec statefulset/langfuse-postgresql -- \
  pg_dump -U postgres -Fc langfuse > "langfuse-pg-$(date +%F).dump"
```

Keep the dump with the studio's own backups.

### 5.2 ClickHouse, Keeper and SeaweedFS (traces)

Use Longhorn backups of the claims in `reva-observability`. In the Longhorn UI, add a recurring **backup** job (daily, keep 14) to the volumes of the ClickHouse, Keeper, SeaweedFS and Valkey claims, or label them for an existing recurring-job group:

```bash
kubectl -n reva-observability get pvc
```

Take a manual Longhorn backup of the same volumes before every upgrade.

### 5.3 Secrets

```bash
kubectl -n reva-observability get secret reva-langfuse-app reva-langfuse-init \
  langfuse-postgresql-auth langfuse-redis-auth langfuse-clickhouse-auth langfuse-s3-auth -o yaml
```

Store the output in the college password vault, never in the repository or a ticket.

### 5.4 Restore

1. `helm -n reva-observability uninstall langfuse`. Claims and generated Secrets are kept.
2. Restore each ClickHouse, Keeper and SeaweedFS volume from its Longhorn backup over the kept claim.
3. Install again (2.4) with the same `values.yaml` and version as the backup.
4. Restore PostgreSQL:

```bash
kubectl -n reva-observability exec -i statefulset/langfuse-postgresql -- \
  pg_restore -U postgres -d langfuse --clean --if-exists < langfuse-pg-<date>.dump
kubectl -n reva-observability rollout restart deployment/langfuse-web deployment/langfuse-worker
```

5. Repeat the checks in 2.5.

## 6. Remove

Switch sending off in the studio, then:

```bash
helm -n reva-observability uninstall langfuse
```

This keeps the claims and the generated Secrets. To remove the data as well, after a final backup: `kubectl delete namespace reva-observability`.

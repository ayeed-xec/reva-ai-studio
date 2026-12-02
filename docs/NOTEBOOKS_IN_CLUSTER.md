# Notebooks in the cluster (stage 2)

This moves server notebooks from the rivo pilot hub to JupyterHub in the cluster (namespace `reva-notebooks`). Nothing in REVA AI Studio's code changes; only `studio.toml` does. Files are in `deploy/cluster/`.

Steps marked **ADMIN** change the cluster and need the cluster admin's approval before you run them. Everything else is read-only or runs on your own machine.

## What this sets up

| Piece | How |
|---|---|
| Hub | Zero to JupyterHub chart `4.4.5` (pinned), KubeSpawner, no sign-in page: REVA AI Studio starts servers through the hub's REST API, as on rivo. |
| Student servers | One pod each, on the GPU workers (label `reva.miphi.ai/workload` is `student` or `researcher`), CPU only, no GPU request. Standard: 1 core, 1 GB. Large: 2 cores, 4 GB. A lab's `memory_mib` still applies (256 to 4096). |
| Isolation | Non-root, read-only root, all capabilities dropped, no service account token. Network: a student pod may reach only the hub, the name server, REVA AI Studio's gateway and the package mirror. |
| Homes | One Longhorn volume per student (5 GB), named `reva-home-<user>`. |
| Idle stop | A server stops after 30 minutes without activity. The home is kept. |
| Address | Its own host name, `notebooks.example.org` (placeholder). The hub API on that name answers only REVA AI Studio's host. |

### Why a separate host name

Security review finding H1: on rivo, notebook servers were served under the Studio address, so a student's page could run with the Studio session. In the cluster the notebooks have a different host name. The Studio session cookie is host-only (`__Host-`) and is never sent to the notebook host, and Studio refuses writes from another origin. Do not put the hub under the Studio host name.

## 1. Prerequisites

Get these before you start:

1. A DNS name for the hub from IT, pointing at the cluster's ingress (placeholder `notebooks.example.org`).
2. A TLS certificate for that name as a Kubernetes secret `reva-notebooks-tls` in `reva-notebooks` (type `kubernetes.io/tls`). Use cert-manager if the cluster has it, otherwise IT's certificate.
3. Addresses (as `/32` or a small range): REVA AI Studio's host, the Studio gateway that notebooks call, and the package mirror. They replace the `192.0.2.x` placeholders in `jupyterhub-values.yaml` (`singleuser.networkPolicy.egress`) and `networkpolicy.yaml` (`whitelist-source-range`; this must be the address the ingress sees for Studio).
4. The notebook image built from `deploy/rivo/jupyterhub/notebook/` and pushed to the registry, then its name in `singleuser.image`. Use an image digest for production. Also set `PIP_INDEX_URL` and `OPENAI_BASE_URL` in `singleuser.extraEnv` to the real mirror and gateway addresses.
5. Check on the cluster: the Longhorn storage class is called `longhorn`; the ingress controller's namespace is `ingress-nginx` (it is `kube-system` on some Rancher setups; change `hub.networkPolicy.ingress` to match); the GPU workers have no taint that blocks pods (if they do, add `singleuser.extraTolerations`).
6. `kubectl` and `helm` 3.x on your machine, with access given by the admin.

Check the values render before anything is installed. This contacts no cluster:

```bash
helm repo add jupyterhub https://hub.jupyter.org/helm-chart/
helm template reva-notebooks jupyterhub/jupyterhub --version 4.4.5 --namespace reva-notebooks --values deploy/cluster/jupyterhub-values.yaml > /dev/null
```

## 2. Install (ADMIN)

Ask the cluster admin to approve and run, or run with their approval:

```bash
kubectl apply -f deploy/cluster/notebooks-rbac.yaml
kubectl --namespace reva-notebooks create secret generic reva-studio-hub-token --from-literal=token="$(openssl rand -hex 32)"
helm upgrade --install reva-notebooks jupyterhub/jupyterhub --version 4.4.5 --namespace reva-notebooks --values deploy/cluster/jupyterhub-values.yaml --timeout 10m --wait
kubectl apply -f deploy/cluster/networkpolicy.yaml
```

Keep the token: REVA AI Studio needs the same value (step 5). Read it back with `kubectl --namespace reva-notebooks get secret reva-studio-hub-token -o jsonpath='{.data.token}' | base64 -d` and put it in the file `studio.toml` points to for the hub token, on the Studio host only.

## 3. Verify

1. `kubectl --namespace reva-notebooks get pods` shows `hub` and `proxy` ready.
2. `https://notebooks.example.org/hub/api` from any machine other than Studio's host answers 403. From Studio's host it answers with a version.
3. Start a test server through the API as Studio would (replace the token and user):

   ```bash
   curl -sS -X POST -H "Authorization: token $TOKEN" https://notebooks.example.org/hub/api/users/testuser1
   curl -sS -X POST -H "Authorization: token $TOKEN" https://notebooks.example.org/hub/api/users/testuser1/server
   ```

4. The pod lands on a worker with the workload label and has no GPU and no token:

   ```bash
   kubectl --namespace reva-notebooks get pod -l component=singleuser-server -o wide
   kubectl --namespace reva-notebooks get pod -l component=singleuser-server -o jsonpath='{.items[0].spec.automountServiceAccountToken}{"\n"}'
   ```

   The second command prints `false`.
5. Isolation: from the pod, the Kubernetes API and any other address must not answer, and the mirror and gateway must. Use `kubectl exec` with `python -c` and a socket test.
6. The home volume is named as the migration script expects: compare `kubectl --namespace reva-notebooks get pvc` for `testuser1` with the name `migrate-homes.sh --dry-run` prints for the same user. If they differ, stop and fix `pvcNameTemplate` first.
7. Idle stop: leave the server for 30 minutes; it stops and the volume stays.

Then delete the test user's server and volume.

## 4. Migrate the homes (ADMIN approval for the cluster access)

Run on rivo, where the pilot's volumes are, with `kubectl` pointed at the cluster (the `reva-home-migrator` role in `notebooks-rbac.yaml` is all it needs; the admin binds it to your account). Stop the pilot's notebook servers first, or the copy would miss files.

Rehearse first. This changes nothing; it lists each student, the volume name and a checksum of the files:

```bash
sh deploy/cluster/migrate-homes.sh --dry-run --image REGISTRY/reva/notebook:1
```

Then copy (ADMIN approval):

```bash
sh deploy/cluster/migrate-homes.sh --image REGISTRY/reva/notebook:1
```

For each student the script creates the volume if needed, copies the home with `tar`, compares checksums of every file on both sides, and only then writes a marker file. It can be run again: a student already done is skipped, and a cluster copy is never overwritten, even if the rivo copy changed afterwards. A line starting `FAILED` means that student's copy did not match; run again. Test with `--user NAME` first.

Limits: a student's user name must be letters, digits, dot, dash or underscore; others are reported and skipped. Open a few migrated homes through the hub before telling anyone.

## 5. Switch REVA AI Studio (ADMIN approval for the Studio host)

1. In `studio.toml` change the hub's `hub_url` from the rivo address (`http://127.0.0.1:8000/jupyter/`) to `https://notebooks.example.org/` (the hub is at the root of its own host) and put the token from step 2 in the file the hub token setting points to.
2. Set the notebook origin to `https://notebooks.example.org`, so students are sent to the notebook host and never to a path under the Studio host. If the Studio release you run has no setting for it yet, stop here and ask the platform team; do not serve `/jupyter/` under the Studio host.
3. Remove the `/jupyter/` include from the Studio site's nginx and reload.
4. Restart REVA AI Studio, open a Year 1 lab and a server lab as a test student.
5. Run the Gate 2 class of 60 again, then the 300-student simulation (WP-50).

## 6. Roll back

Switching back needs nothing from the cluster:

1. Put the rivo `hub_url`, the rivo token file and the `/jupyter/` include back; restart Studio.
2. Start the rivo hub again (`systemctl start reva-jupyterhub`). Its volumes were only read, so they are intact, but work students did in the cluster is not in them.

To remove the cluster hub (ADMIN): `helm uninstall reva-notebooks --namespace reva-notebooks`, then `kubectl delete -f deploy/cluster/networkpolicy.yaml`. Student volumes remain until you delete them; take a Longhorn snapshot first if you do.

## Open points

- Lab bundles: on rivo the hub unpacks a lab bundle from Studio's file store and mounts it into the pod. The cluster hub has no access to that store, so `bundle` in the start request is ignored until the platform team decides how pods get lab files.
- Signing in: the hub has no sign-in page (as on rivo). How a student's browser is let into the notebook host without the Studio session needs the platform team's decision before the first class.
- The memory option and the Standard and Large choices are both applied by the hub; check on the test server in step 3 that a `memory_mib` sent by Studio wins over the profile.

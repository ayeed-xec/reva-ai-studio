# Deploy a new AI Studio release to the cluster

This is how every release of `aistudio.reva.edu.in` is rolled out. Use these steps every time: the same way as the last deploy.

- **No Rancher.** You don't need a Rancher sign-in or a kubeconfig on your own machine. `kubectl` runs on cp-1 over SSH.
- **No `v*` tag.** Don't push one: it starts `.github/workflows/deploy-rivo.yml`, which deploys to the old rivo host.

## Where it runs

| What | Value |
|---|---|
| Control-plane host | `administrator@10.37.0.12` (cp-1), reached over the REVA VPN |
| Namespace | `reva-studio` |
| Deployment | `studio-server`, with containers `studio-server` and `ca-bundle`, which both use the studio image |
| Image | `ghcr.io/ayeed-xec/reva-ai-studio:<short sha of main>` |
| Backup job | CronJob `studio-backup` |

## 1. Connect

Connect the VPN, then open one SSH control connection and keep it for the session. The operator types the password. Automated tools and agents must not type it.

```bash
ssh -M -S /tmp/reva-cp1.sock -o ControlPersist=8h -fN administrator@10.37.0.12
ssh -S /tmp/reva-cp1.sock -O check administrator@10.37.0.12
```

Run every later command through this connection:

```bash
ssh -S /tmp/reva-cp1.sock administrator@10.37.0.12 '<command>'
```

If you get `Operation timed out` on port 22, the VPN is down. If the socket file is missing, open the connection again.

## 2. Build the image

Merge to `main` first, then build from it:

```bash
gh workflow run "Studio image" --repo ayeed-xec/reva-ai-studio --ref main -f tag=<shortsha>
gh run list --repo ayeed-xec/reva-ai-studio --workflow "Studio image" --limit 1
```

Wait until the run succeeds. A tag is never published twice.

## 3. Check what changes

Before touching the cluster, write down:

- **The image running now:**

  ```bash
  kubectl -n reva-studio get deploy studio-server -o jsonpath='{.spec.template.spec.containers[*].image}'
  ```

  This is the rollback target.
- **New migrations:**

  ```bash
  git diff --name-only <old>..<new> -- crates/studio-db/migrations
  ```

  The server applies them when it starts.
- **Any new feature that is off by default.** For example, **Researcher phase** in Studio settings → Features. An admin turns it on after the deploy.

## 4. Back up, then roll out

Show these commands to the operator and wait for an OK before running them.

```bash
kubectl -n reva-studio create job --from=cronjob/studio-backup pre-<shortsha>
kubectl -n reva-studio wait --for=condition=complete job/pre-<shortsha> --timeout=15m
kubectl -n reva-studio logs job/pre-<shortsha> --tail=5

I=ghcr.io/ayeed-xec/reva-ai-studio:<shortsha>
kubectl -n reva-studio set image deploy/studio-server studio-server=$I ca-bundle=$I
kubectl -n reva-studio rollout status deploy/studio-server --timeout=10m
```

The site may return 503 for up to a minute while the new pod starts.

## 5. Check it

```bash
curl -s -o /dev/null -w '%{http_code}\n' https://aistudio.reva.edu.in/healthz
curl -s -o /dev/null -w '%{http_code}\n' https://aistudio.reva.edu.in/readyz
kubectl -n reva-studio get pods -l app=studio-server
kubectl -n reva-studio logs deploy/studio-server -c studio-server --since=10m | grep -E '"(WARN|ERROR)"'
kubectl -n reva-inference get pods | grep student
```

All of these must hold:
- Both health endpoints return `200`.
- The pod is `Running` with 0 restarts.
- No new `WARN` or `ERROR` lines appear.
- The inference engines are still `Running`.
- A chat request through `/api/gateway/v1` answers.

## 6. If it fails

Stop and show the error. Don't change anything else without the operator's OK. Then propose one of these:

- **No new migrations:** set the image back to the previous tag, using the same `set image` command.
- **New migrations:** don't roll back the program alone, because the old program doesn't know the new tables. Either roll forward with a fixed image, or restore the `pre-<shortsha>` backup as in `deploy/k8s/README.md`, *Move from the old host*, step 3, and run the old image on it. Anything entered after the backup is lost.

## Rules

- Never print, echo, commit or paste secrets.
- Change the server, the cluster or the engines only after the operator OKs the exact command.
- Record each deploy in the commit or PR: the old and new image, the backup name, and the checks run.

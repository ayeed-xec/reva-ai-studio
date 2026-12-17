# REVA AI Studio: IT handover

Status: draft for REVA IT review, 3 December 2026 (work package WP-54). Describes `main` as of this date. The development host last known to run it is `rivo.race.reva.edu.in` on release v0.2.0-rc.2.

This is the one document IT needs to run REVA AI Studio and to answer "what does this system reach, and what can reach it". It does not repeat the design; it points to [ARCHITECTURE.md](ARCHITECTURE.md), [RUNBOOK.md](RUNBOOK.md), [SECURITY_REVIEW.md](SECURITY_REVIEW.md) and [deploy/rivo/README.md](../deploy/rivo/README.md) where they already say something.

Marks used below:

- **[verify]** means the fact is not confirmed on the live host or with MiPhi. Every one is collected in section 11.
- Names in angle brackets, and the host names `studio.example.org`, `notebooks.example.org`, `registry.example.org`, are placeholders for values that are not public or not decided. The only real host names in this document are `rivo.race.reva.edu.in` (development host) and `aistudio.reva.edu.in` (MiPhi's cluster front door), both already public in [ARCHITECTURE.md](ARCHITECTURE.md).
- No secret value, address, personal e-mail address or tenant identifier appears here. Secrets are described by the role of the file that holds them.

## 1. The short answer

**What REVA AI Studio reaches.** Outbound HTTPS on port 443, from one host, to:

1. `aistudio.reva.edu.in`: the model router (`/student/v1`), the Kubernetes API through Rancher's proxy (`/k8s/clusters/local/...`), Prometheus and Alertmanager through the same proxy, and Rancher's own management API (`/v3`). All of it with one Rancher API key today (section 4.3).
2. Microsoft Entra ID, for sign-in (in production; the development host uses local accounts). Single sign-on is set up from **Administration, Sign-in** in the studio (section 4.5), not by editing files.
3. An SMTP relay and Microsoft Teams webhooks, only if notifications are configured.
4. Optionally, depending on which plugins are on: a JupyterHub (on the same host or in the cluster), the local Docker daemon (grading), and any extension services an administrator approves.
5. Only if the Kaggle feature is on: `www.kaggle.com` (the Kaggle API) and `storage.googleapis.com` (where Kaggle sends dataset and output downloads). Each person uses their own Kaggle account (section 4.7).

It never uses SSH to the cluster, never uses a person's Rancher login, and never opens a connection to a student's machine.

**What reaches REVA AI Studio.** Browsers on port 443 through nginx, and nothing else on the network by design. Everything else listens on the loopback address of the host only. Nothing in the cluster connects inward today. Two optional exceptions: extension services calling the public API (through nginx), and, once notebooks move into the cluster (stage 2), notebook pods calling the model gateway and the hub's API being called by Studio (section 3).

**What can do the most damage if its credential leaks.** The Rancher API key (it is a no-scope key, so it carries every right of the Rancher user who created it), the database password, the notebook hub token, and anyone who can run Docker on the host (root-equivalent). Section 4 lists each and how to reduce it.

**What is kept.** Names, roll numbers and e-mail addresses of enrolled students, submissions and scores, who did what (audit), and usage counts. Studio stores no chat or prompt text; when `[telemetry.langfuse]` is on, the Langfuse on the MiPhi cluster keeps prompts and answers unless an administrator turns content capture off (deploy/langfuse/README.md). Nothing is deleted automatically. Section 5.

## 2. Components and listening ports

One host runs everything, as the deploy user, from systemd user units. Layout and units are described in [RUNBOOK.md](RUNBOOK.md); `deploy/rivo/install.sh` creates them. The install base is `reva-studio` under the deploy user's home directory (written `$base` below).

| Port | Bound to | Process | What it is | Reachable from |
|---|---|---|---|---|
| 80, 443 | public interface | nginx (existing, managed by root or IT) | Redirect to HTTPS, TLS, proxy to Studio. Reference site: `deploy/rivo/nginx/reva-studio.conf` | Browsers. Who may reach it (campus only or internet) is IT's decision **[verify]** |
| 8787 | 127.0.0.1 | `studio-server` (user unit `studio-server.service`) | The web app, the API, the model gateway, the background workers. `/healthz`, `/readyz` | nginx only |
| 9464 | 127.0.0.1 | `studio-server` | `/metrics` for Prometheus, no sign-in | Local only. Nothing scrapes it today **[verify]** |
| 5432 | 127.0.0.1, plus a Unix socket in `/tmp` (mode 0700) | PostgreSQL (user unit `studio-pg.service`) | The only database. Password sign-in (scram-sha-256) over TCP, peer login on the socket | Local only |
| 18787, 19464 | 127.0.0.1 | a second `studio-server` | Exists only while `restore-rehearsal.sh` runs (section 6) | Local only |
| 22 | host | sshd | Operators. CI deploy over SSH is off unless four repository secrets are set (section 4.2) | IT's rules |
| 8000 | 127.0.0.1 | JupyterHub proxy | `/jupyter/` front of the notebook hub. Only if server notebooks are installed | Local only |
| 8001 | 127.0.0.1 | JupyterHub's HTTP proxy control port | Hub to proxy | Local only |
| 8081 | 127.0.0.1 | JupyterHub | The hub's REST API (Studio calls it with the hub token) | Local only |
| 8100 | the Docker bridge address of network `reva-notebooks` | nginx "edge" site | The only place student notebook containers can reach: a fixed list of hub API paths, the model gateway, and the package mirror. Everything else answers 403 | The bridge only. `iptables` chain `REVA-NOTEBOOKS` rejects everything else from the bridge |

Not on this host and not used by Studio: SSH on port 32222 of the researcher worker (MiPhi's session pods; students and researchers use it themselves with their own keys, Studio never does).

Server notebooks (the last four rows) are not installed on the development host at the time of writing: notebooks open in the browser only **[verify]**.

Processes started by Studio on demand: Docker containers for grading (`docker run --network none ...`, section 4.2) when the grading plugin is enabled; none otherwise.

## 3. Connections

### 3.1 Inbound: what reaches the system

| From | To | Port, protocol | Why | Credential |
|---|---|---|---|---|
| Browsers (students, faculty, researchers, admins) | nginx | 443 HTTPS (80 redirects) | Everything in the web app. Sign-in rate limited per address by nginx | Session cookie `__Host-studio_session` (Secure, HttpOnly, SameSite=Lax, 12 hours) after sign-in |
| nginx | `studio-server` | 8787 HTTP, loopback | Reverse proxy. Passes the client address in `X-Forwarded-For` | none (loopback) |
| nginx | JupyterHub proxy | 8000 HTTP, loopback | `/jupyter/` for server notebooks. The reference site removes the Studio session cookie from these requests (finding H1 in [SECURITY_REVIEW.md](SECURITY_REVIEW.md)) | Hub token, added server side |
| Notebook containers (Docker bridge) | nginx edge, then the hub API, the model gateway, the package mirror | 8100 HTTP on the bridge | Student code starts, reports activity, calls the model, installs packages | Per-person, per-lab lab token for the gateway (12 hours); hub OAuth for the hub |
| Extension services (any host an admin approves) | `studio-server` through nginx | 443 HTTPS, `/api/extensions/v1/*` | Extensions read users, store values, publish events | Installation token limited to the permissions an admin approved |
| Extension services and anyone | `studio-server` through nginx | 443 HTTPS, `/.well-known/jwks.json` | Public keys to verify the signed requests Studio sends to extensions | none (public keys) |
| Operators | the host | 22 SSH | Install, upgrade, backups, logs | SSH keys, IT's policy |
| GitHub Actions (optional) | the host | 22 SSH | `deploy-rivo.yml` copies a release and runs `install.sh` | Repository secrets `RIVO_SSH_HOST`, `RIVO_SSH_USER`, `RIVO_SSH_KEY`, `RIVO_SSH_KNOWN_HOSTS`. The job is skipped while any is unset. Deploys are manual today |
| Prometheus (nobody today) | `studio-server` | 9464 HTTP, loopback only | Studio's own metrics | none |
| Microsoft Entra ID | none | none | Sign-in is a browser redirect: the browser goes to Entra and back to `/api/auth/oidc/callback`. Entra never connects to Studio | none |
| Dataset copy Jobs in `reva-finetune` (MiPhi's cluster) | `studio-server` through nginx | 443 HTTPS, `GET /api/datasets/sync/files` only | Download one dataset version as an archive to copy it onto the `studio-datasets` or `finetune-datasets` claim (RUNBOOK 9.10). Allowed by the `studio-workloads-egress` policy | A one-time token per copy Job, valid only while that Job runs and only for that version. It sits in the Job's environment |

Stage 2 only (notebooks moved into the cluster, [NOTEBOOKS_IN_CLUSTER.md](NOTEBOOKS_IN_CLUSTER.md)): notebook pods in namespace `reva-notebooks` call Studio's model gateway at the public address (443), and the hub's API on `notebooks.example.org` answers only Studio's host address (ingress allow-list, then a default-deny network policy). This needs a DNS name and certificate from IT and the host address as the cluster sees it **[verify]**.

### 3.2 Outbound: what the system reaches

All outbound traffic is made by `studio-server` unless the "From" column says otherwise. Which rows exist depends on which plugins are enabled in `studio.toml` (section 7).

| From | To | Port, protocol | Why | Credential | On when |
|---|---|---|---|---|---|
| studio-server | `aistudio.reva.edu.in` `/student/v1`, and `/researcher/v1` when `[inference.researcher]` is set | 443 HTTPS | Chat, model list, embeddings, the gateway for lab code and access keys | Rancher API key sent as a bearer token to MiPhi's `inference-auth`. Files: the router token, and the researcher router token | `[inference] adapter = "vllm_router"` |
| studio-server | `aistudio.reva.edu.in` `/k8s/clusters/local/api/v1/namespaces/cattle-monitoring-system/services/http:rancher-monitoring-prometheus:9090/proxy` | 443 HTTPS | GPU memory, utilisation, temperature, power; idle detection for bookings; alerts | Rancher API key (bearer). File: the metrics token | `[metrics] adapter = "prometheus"` |
| studio-server | `aistudio.reva.edu.in` `/k8s/clusters/local/` (Kubernetes API through Rancher) | 443 HTTPS | Read nodes and pods; create, get, list and delete pods and jobs in the listed namespaces (`reva-finetune`, `reva-sessions`) | Rancher API key (bearer). File: the compute token | `booking`, `finetune` or `queue` enabled |
| studio-server | `aistudio.reva.edu.in` `/k8s/clusters/local/` | 443 HTTPS | aiDAPTIV sessions: read the `finetune-config` and `finetune-pod-template` config maps, list pods, create a researcher's home claim if missing, create (server-side apply) and delete `aidaptiv-<user>` pods in `reva-finetune` | Rancher API key (bearer). File: the console token | `[booking.aidaptiv] enabled = true` and the Features switch on |
| studio-server | `aistudio.reva.edu.in` `/k8s/clusters/local/` | 443 HTTPS | aiDAPTIV fine-tuning runs: create (server-side apply), read, list and delete `aidaptiv-job-<run>` Jobs and their pods in `reva-finetune`, and read the last lines of their log. The Job's pod is privileged so it can hide the GPUs it was not given (RUNBOOK 9.14) | Rancher API key (bearer). File: the console token | `[finetune.aidaptiv] enabled = true` |
| studio-server | `aistudio.reva.edu.in` `/k8s/clusters/local/` | 443 HTTPS | The cluster console: read nodes, namespaces, pods, events, config maps, services, volumes, deployments and the `vllmruntimes` objects; Alertmanager and Prometheus through the service proxy. Changes (cordon, drain, restart, edit, expand or delete volumes, switch models, start or stop engines, download or remove model folders) are applied only when `dry_run_only = false` | Rancher API key (bearer). File: the console token (same file is used for the next row) | `clusterops` enabled |
| studio-server | `huggingface.co` | 443 HTTPS | Settings, Connections checks a saved Hugging Face token (`/api/whoami-v2`). Model downloads themselves run in the helper pod on the cluster, which reaches `huggingface.co` from there | The Hugging Face token, saved encrypted in Settings | A token saved in Settings |
| studio-server | `aistudio.reva.edu.in` `/v3/...` (Rancher's management API) | 443 HTTPS | List and, when `dry_run_only = false`, create Rancher users, bind project roles, deactivate users | same key | `clusterops` enabled |
| studio-server | `login.microsoftonline.com` (the issuer in `studio.toml`): discovery document, token endpoint, signing keys | 443 HTTPS | Sign-in with OpenID Connect and PKCE. Scopes `openid profile email`. The id token only proves who the person is; the studio decides their role. The `groups` claim is read only when `[identity.groups]` is set | Client id plus client secret (secret file) | `[identity] adapter = "oidc"` |
| studio-server | `login.microsoftonline.com` token endpoint, `graph.microsoft.com`, and the OneDrive download hosts Graph redirects to (`<tenant>-my.sharepoint.com`) | 443 HTTPS | OneDrive import on the Datasets page: list a person's folders and copy the files they choose (section 4.6). Downloads follow Graph's short-lived download address without the person's token | The same Entra application; one sealed refresh token per person who connected | `[datasets.onedrive]` set and single sign-on is Entra |
| studio-server | `www.kaggle.com` `/api/v1/` (datasets list, view and download; kernels push, status and output), and `storage.googleapis.com`, where Kaggle redirects dataset and output downloads | 443 HTTPS | Kaggle on the Datasets and notebook pages: search Kaggle, import a dataset into the library, push a person's notebook to their own Kaggle account to run on Kaggle's GPU, and pull its output back (section 4.7). Downloads from `storage.googleapis.com` carry no Kaggle key | Each person's own Kaggle username and API key, sealed in the secret store; no studio-wide Kaggle account | `kaggle` in `[plugins] enabled` |
| studio-server | SMTP relay `<SMTP_HOST>` | 587 (STARTTLS), 465 (TLS) or 25 (plain, not recommended) | E-mail notifications | Optional user name plus password file | `[notifications.smtp]` set |
| studio-server | The Teams webhook address in each webhook file (host chosen by Microsoft when the webhook is created) | 443 HTTPS | Teams channel notifications | The webhook address itself is the secret. Must be `https` | `[[notifications.teams]]` set |
| studio-server | JupyterHub: `http://127.0.0.1:8000/jupyter/` on the pilot host, `https://notebooks.example.org/` in stage 2 | 8000 HTTP loopback, or 443 HTTPS | Start, stop and proxy student notebook servers | Hub service token (file). Scopes in section 4.2 | `[notebooks.hub]` and `server_origin` set |
| studio-server | the local Docker daemon (Unix socket) | local | Run the grader image for each submission: `--network none`, read-only, no capabilities, one CPU, 1 GiB, 256 processes, time limit | Membership of the `docker` group (root-equivalent) | `[grading] adapter = "docker"` |
| studio-server | Extension services at the base URLs in their approved manifests | HTTP or HTTPS, as in the manifest | Proxied routes, signed webhooks, health polls, scheduled callbacks | Ed25519-signed request token (60 seconds), HMAC-signed webhooks | `[extensions]` set and an admin has installed an extension |
| JupyterHub on the host | Docker daemon, Docker Hub or the registry for the notebook image | local, 443 | Start notebook containers; image is built locally by `install.sh` | `reva-hub` in the `docker` group | Server notebooks installed |
| Notebook containers | only the edge on port 8100 (section 2) | 8100 | Hub, gateway, package mirror | see 3.1 | Server notebooks |
| Operator machine (not the host) | `github.com` releases | 443 | Download the release tarball, then copy it to the host | GitHub account | At each upgrade |
| The host, at install time only | PyPI, the npm registry, the Docker registry for base images | 443 | `deploy/rivo/jupyterhub/install.sh` installs the hub and builds the notebook image | none | Installing server notebooks |
| Cluster nodes (not the host) | `registry.example.org` or `ghcr.io` | 443 | Pull the grader, GPU session, trainer and notebook images named in `studio.toml` | An image pull secret if the registry is private **[verify]** | Booking, fine-tune, queue, stage 2 notebooks |
| The host | DNS, NTP, the OS update mirrors | standard | Host housekeeping | none | Always |

Studio never reaches: the researcher SSH port 32222, a student machine, Redis or any broker (there is none), or any URL taken from a user's request (SSRF review in [SECURITY_REVIEW.md](SECURITY_REVIEW.md) section 1). Extension base URLs come from a manifest an administrator approves, which is why only admins can install extensions.

## 4. Accounts and credentials

### 4.1 Rules for every secret file

- Secrets live in separate files, never in `studio.toml`, a command line, or the repository. `studio.toml` holds only the file's location.
- Secrets an administrator types into **Administration, Sign-in** or **Administration, Connections** are not files: they are sealed with AES-256-GCM and kept in the database (table `studio_secrets`). The key that opens them is one file on the host, `[secret_store] key_file` (default `secret_store.key` next to `studio.toml`, mode 0600), written the first time the server starts. The screens never show a saved secret again; they show only when it was set and by whom. A secret saved in the studio wins over the file named in `studio.toml` for the same connection.
- Directory mode 0700, file mode 0600, owned by the deploy user. `studio-server` refuses to start (and `--check-config` fails) on a secret file readable by every user.
- `studio-backup` copies the whole secrets directory and `studio.toml` into each archive (section 6), at mode 0600 and on the same host. That protects against a lost file, not a lost disk: keep your own sealed copy, off the host, of every secret below that cannot be re-issued, and note where it is.

Roles of the secret files, as they are referenced from `studio.toml`:

| File role | Config key | Holds | Can be re-issued? |
|---|---|---|---|
| Database password | file `db_password` and generated `database_url` (a connection URL that contains it) | PostgreSQL password of role `reva_studio` | Yes: run `postgres-setup.sh` with a new password file |
| Router token | `[inference] token_file` | A Rancher API key | Yes, by a Rancher user |
| Researcher router token | `[inference.researcher] token_file` | A Rancher API key (may be the same file as the router token) | Yes, by a Rancher user |
| Metrics token | `[metrics] token_file` | A Rancher API key | Yes |
| Compute token | `[compute] token_file` | A Rancher API key | Yes |
| Console token | `[clusterops] token_file` | A Rancher API key (used for both Kubernetes and `/v3`) | Yes |
| Identity client secret | `[identity] client_secret_file` | Entra application client secret | Yes, in Entra; has an expiry set at creation |
| Local account passwords | `[[identity.accounts]] password_file` | Passwords of local sign-in accounts (development host) | Yes |
| Hub token | `[notebooks.hub] token_file`, plus a hub-side copy | Shared secret between Studio and JupyterHub | Yes; replace both copies and restart both |
| SMTP password | `[notifications.smtp.credentials] password_file` | Mail relay password | Yes |
| Teams webhook | `[[notifications.teams]] webhook_file` | Teams webhook address | Yes, create a new webhook |
| Extension signing seed | `[[extensions.signing_keys]] seed_file` | 64 hex digits (32 random bytes) for an Ed25519 key | Yes; add a new key, then remove the old one |
| Extension installation secret | `[extensions] secret_file` | 64 hex digits; derives every installation's webhook secret | **No**: changing it invalidates every installed extension's webhook secret and token handling. Back it up |
| Notebook hub cookie secret | hub state directory, created by JupyterHub | Hub browser cookie key | Yes (users sign in again) |
| Secret-store key | `[secret_store] key_file`, default `secret_store.key` next to `studio.toml` | 32 random bytes (base64) that seal every secret saved from the admin screens | **No**: without it, every secret saved in the studio must be typed in again. `studio-backup` copies it next to `studio.toml`; keep your own copy too. The server refuses to start with a different key rather than lose the saved secrets |
| Emergency administrator password | `[emergency_admin] password_file` | Password of the one account that may sign in with a password while single sign-on is on | Yes: replace the file and restart |

### 4.2 Accounts and who rotates them

| Account | What it can do | Scope | Who rotates, how, how often |
|---|---|---|---|
| Deploy user on the host | Owns the install base, the database server, the secrets and all user units; lingering is enabled so units survive logout. Everything Studio does runs as this user | Host account, no root. Root is needed only for `loginctl enable-linger` (once), nginx, the notebook hub install and the notebook firewall | IT, by the host's account policy |
| PostgreSQL role `reva_studio` | Owns database `reva_studio`: read and write every Studio table. The server's operating system user is also the PostgreSQL superuser through the local socket (initdb default) | Loopback and socket only | Operator: new password file, `postgres-setup.sh` rewrites `database_url`, restart both units. After a suspected leak, not otherwise on a schedule |
| Rancher API key (one key, four files, today) | Everything the Rancher user that created it can do, on every cluster, because its scope is "No Scope". See 4.3 | `aistudio.reva.edu.in` | MiPhi/IT (Rancher user). Section 4.4 for the procedure. The key has a 90 day life, created 2 December 2026, so it expires about 2 March 2027 **[verify in Rancher]** |
| Rancher users Studio creates | When `clusterops.dry_run_only = false`: Studio can create users, bind project roles and deactivate users | Rancher | An admin through the console; recorded in the audit table |
| Entra application registration | Lets Studio ask Entra to sign people in. It proves identity only and cannot read the directory: Studio only reads the token Entra hands the browser. No groups claim and no groups are needed | REVA's tenant | IT. Client secret: renew before its expiry, paste the new one in **Administration, Sign-in**, test and turn on (no restart). If the secret is still in a file named in `studio.toml`, replace the file and restart instead |
| Emergency administrator | Signs in with a password while single sign-on is on, so that a broken Entra setting cannot lock every administrator out. Holds the Admin role | Studio | The operator, by replacing `[emergency_admin] password_file` and restarting. Use only when single sign-on is broken |
| Studio roles | Decide who is Admin, Faculty, Student or Researcher. The studio decides (the default for rivo and production): a first sign-in gets the default role (Inference only: AI chat and nothing else), and an admin changes the role on Administration, People, or adds the person with a role before their first sign-in. A role set in the studio stays at later sign-ins. Optional: Entra groups mapped to roles on Administration, Sign-in (or in `[identity.groups]`) decide at every sign-in; a person in no mapped group gets the default role | Studio database (Entra groups only with a group map) | AI Lab administrators on People |
| Disabled people | An admin presses Disable on People: the person is signed out, cannot sign in, and their access keys stop working; their Rancher account, if any, is turned off. Enable reverses it, keys included | Studio database | AI Lab administrators on People |
| Local accounts | Sign in with a username and password, no Entra. Passwords are stored as Argon2id hashes. Five wrong passwords pause an account for 15 minutes | Development host. Production uses Entra only: `[identity]` has either adapter, not both | The account owner; an admin resets by replacing the password file and restarting |
| JupyterHub service token | Studio's account in the hub with scopes `admin:users`, `servers`, `tokens`, `access:servers`: it can create users, start and stop anyone's notebook server and mint tokens for them. Treat it as hub admin | Hub only | Operator: write a new token to both files, restart both services |
| `reva-hub` system user | Runs the hub. Member of group `docker`, which is root-equivalent on the host; may also join group `reva-studio` to read lab bundles | Host | IT |
| Studio's right to run Docker (grading) | Starting containers with the grader image. Membership of group `docker` is root-equivalent on the host | Host | IT decides whether grading runs on this host at all **[verify]** |
| Extension signing key | Signs the requests Studio sends to extensions; public half at `/.well-known/jwks.json` | Studio to extensions | Operator: add a new key id, then remove the old one after extensions have refreshed their key set |
| Extension installation tokens | Let one extension call the public API with the permissions an admin approved. Stored as SHA-256 hashes | One extension | An admin reinstalls or re-approves the extension |
| Lab tokens and personal access keys | One person, one lab, 12 hours, stored as SHA-256 hashes, revocable by the owner | The model gateway | Automatic expiry |
| Session cookies | One browser session, 12 hours, stored as a hash, removed on sign-out | Studio | Automatic expiry |
| GitHub repository secrets `RIVO_SSH_*` | SSH to the host as the deploy user and run `install.sh` | Host | Repository owner. Remove them if CI deploys stay off |
| Kubernetes service account `reva-notebook-user` and secret `reva-studio-hub-token` (stage 2) | The first has no token mounted and no rights; the second holds the hub token in the cluster | Namespace `reva-notebooks` | MiPhi/IT |

### 4.3 The Rancher key and its scope

What is in place: one Rancher API key, created without a scope ("No Scope"), valid for 90 days. It is named in four places in `studio.toml` (router, metrics, compute, console), possibly all pointing at the same file **[verify]**. The key was displayed in a terminal session when it was created, so rotate it at the production cut-over even if it has not expired.

What that means:

- A no-scope key is not limited by Rancher: it can do whatever the Rancher user that created it can do, on every cluster and on Rancher itself. Studio does not know which user that is. If the user is a Rancher administrator, the host holds a cluster-admin credential in a file.
- The router also treats the same key as that user's key. Which model tiers answer is decided by the user's project roles (Inference Student, Inference Researcher, Inference All Tiers).
- `[clusterops] dry_run_only = true` (the setting on the development host) makes the console record what it would change and change nothing. That is a guard inside Studio. It does not reduce the key's rights, so a host compromise still reaches the cluster.

What to use instead (advice, to be agreed with MiPhi, who own Rancher):

1. Create a Rancher user that is not a person, for example `reva-studio`, with global role User-Base only, so that it can do nothing outside the projects and clusters it is given.
2. Give that user only the project roles Studio needs: for the router, the Inference tier roles it serves. `inference-auth` runs a Kubernetes access review for each tier's router (`student-router`, `researcher-router`, API group `production-stack.vllm.ai`, namespace `reva-inference`), so the user behind the router token needs Inference Student, and Inference Researcher too once `[inference.researcher]` is set, or Inference - All Tiers. People never need their own Rancher key to call a model: Studio access keys reach both tiers through this one user; for the Kubernetes API, namespaced roles in `reva-finetune`, `reva-sessions` (and `reva-notebooks` in stage 2), plus read of nodes, and read of pods in `reva-inference` if its GPUs should be counted (open question WP-10 in [OPEN_QUESTIONS.md](OPEN_QUESTIONS.md)); Studio never lists pods across all namespaces; for metrics, read of Prometheus through the proxy.
3. Create the API key for that user with a scope of cluster `local`, not "No Scope", and a short life you can manage (90 days is fine; calendar the renewal).
4. Use separate keys, in separate files, for separate jobs, so that the console key is not also the router key: router key, metrics key, compute key (for booking, fine-tune and queue), console key. The console key is the only one that needs the cluster console's rights and, if `clusterops` user management is wanted, the right to call `/v3`; hold back every console right you do not intend to use. A cluster-scoped key may not be allowed to call Rancher's global `/v3` user endpoints: confirm on the Rancher version in use **[verify]**; if not, keep `dry_run_only = true` and manage users in Rancher.
5. Leave `[clusterops] dry_run_only = true` until the key is scoped and MiPhi have agreed which changes Studio may make. Turn it off per decision, not by default.

### 4.4 Rotating the Rancher key

1. In Rancher, as the Rancher user the key belongs to, create the new API key (scope as above).
2. Write the new key into the secret file (mode 0600). Do not paste it into a command line or a chat.
3. Check the file before restarting anything: `$base/current/bin/studio-server --check-config $base/config/studio.toml` prints `config OK`.
4. `systemctl --user restart studio-server.service`, then `curl -fsS http://127.0.0.1:8787/readyz`.
5. Open Chat as a test account and the admin monitoring page; both should answer. If they answer 401 or 403 the key is wrong; put the old file back.
6. Delete the old key in Rancher. Record the new expiry date where the team looks for it.

### 4.5 Sign-in with Entra, and who decides roles

Entra proves who someone is. REVA AI Studio decides what they may do. This is the default, and the setting for rivo and production: leave `[identity.groups]` out of `studio.toml`.

Single sign-on is set up in the studio. An administrator signed in as the emergency administrator (or any Admin) opens **Administration, Sign-in**:

1. IT registers an application (single tenant) in REVA's Entra tenant and adds the **Redirect URI** the screen shows (`<public_url>/api/auth/oidc/callback`) as a Web redirect URI. Add a groups claim (security groups assigned to the application, in the ID token) only if groups are to decide roles. In **Token configuration**, **Add optional claim**, token type **ID**, tick **xms_edov** (email domain owner verified) and save. Without it Entra does not say whether a person's email is verified, so nobody is matched to a person an admin added before their first sign-in, and nobody passes the accepted email domains (see below).
2. On the screen, choose **Microsoft Entra**, paste the directory (tenant) ID, the application (client) ID, the client secret and who gives people access, then **Save draft**. Nothing changes for anyone yet.
3. **Test sign-in** checks that Entra answers, then opens a sign-in in a new tab. Sign in with your own Microsoft account. The screen shows **Passed** or the reason it failed. No session is started by the test.
4. **Turn on**. Everyone who signs in from then on uses Entra. People already signed in stay signed in. The switch needs no restart.

Setting it in `studio.toml` instead still works: put the client secret in the file named by `client_secret_file` (mode 0600), put the tenant's v2 issuer and the application's client id in `[identity]` (section 7) with `adapter = "oidc"`, run `--check-config`, then restart. A sign-in turned on from the screen replaces the one in the file.

While single sign-on is on, only the emergency administrator named in `[emergency_admin]` can still sign in with a password (the sign-in page offers it under **Administrator password sign-in**). Keep that account and its password file: it is how someone fixes a broken Entra setting. `also_admit = ["first.admin@example.org", "demo.admin"]` in `[emergency_admin]` lets the local accounts it names keep signing in with a password too. A named account whose username is an email address is also opened by a Microsoft sign-in with that email, if Microsoft says the email is verified, so both ways lead to the same person. Remove the demo accounts from the list and restart before going to production.

What happens at sign-in, whether single sign-on was turned on from the screen or from the file:

- Only a person whose email address Microsoft confirms (`xms_edov` or `email_verified` is `true`) and whose address ends in an accepted domain can sign in. The domains are on **Administration, Sign-in** under **Who may sign in with single sign-on**: `reva.edu.in` and `race.reva.edu.in` at first, matched as the whole part after the `@`; an empty list accepts every address. Anyone else is refused with a message naming the domains, and no account is created. Password sign-in is not affected.
- A person in no mapped group who has no role of their own gets the **Role for people in no mapped group** from the same panel: **Inference only** at first, which opens AI chat with the class model, My usage, Notifications and What's new, and nothing else.
- **Microsoft groups and roles** on the same page maps an Entra group's Object ID to a global role. A person in a mapped group gets its role at sign-in and loses it when they leave the group; a role given by hand on People stays. While any group is mapped, a token with too many groups to list is refused. While no group is mapped on the page, `[identity.groups]` from `studio.toml` is used if it is set.
- An admin changes anyone's role on Administration, People. The role stays at every later sign-in.
- An admin can add a person before their first sign-in (People, Add a person: name, REVA email and role, plus the classes a faculty member teaches). Their first Entra sign-in with that email picks up the role. The email is matched without regard to case, within the one tenant in `issuer`, and only when the token says the email is verified (`xms_edov` or `email_verified` is `true`). A token without that claim, or with it `false` (a guest account whose mail was set to someone else's address, for example), never picks up the added person's role: the sign-in is refused while any email domain is listed (with an empty list the person becomes a new person with the default role) and the journal shows a warning that names the claim. If a pre-added teacher is refused or signs in without their role, check the optional claim in step 1, then disable the duplicate on People and ask the teacher to sign in again.
- Disable on People signs a person out, refuses their sign-in and stops their access keys. With `[clusterops]` on, it first turns their Rancher account off, and nothing changes if that fails. Enable lets them sign in again but leaves cluster access off: switch it back on in the Cluster access column if they still need it.
- If single sign-on was turned on from the screen and Entra cannot be reached when the studio starts, only the emergency administrator can sign in, and the sign-in page says so. Other local accounts stay shut out until single sign-on works again. Every emergency administrator sign-in while single sign-on is on or broken, and every single sign-on test, is written to the audit log and the journal.

Ask IT to set the application to "assignment required" so that only REVA people the application is assigned to can sign in at all. If IT wants Entra groups to decide roles, map them under **Microsoft groups and roles** on the Sign-in page; that works whether single sign-on was turned on from the screen or from `studio.toml`.

The first admin on a new installation: nobody is an admin until someone makes one. Sign in as the emergency administrator, use People, Add a person to add the real admin's REVA email with the Admin role, then turn on single sign-on. Without `[emergency_admin]`, start once with `adapter = "local"` and one admin account (section 7.1) instead, add the real admin the same way, then switch back to `adapter = "oidc"` and restart. The real admin signs in with Entra and is Admin. rivo already has admins, and they keep their roles.

Cluster accounts: nobody gets a Rancher account by signing in. An admin switches Cluster access on for a person on People, and the studio creates a Rancher user named after the part of their email before the `@` (or their local user name), with basic sign-in and the project roles for their studio role: Inference Student for a Student, Inference Researcher and Finetune Researcher for a Researcher, Inference Researcher for Faculty and Admin. No password is set by the studio: an admin sets the first one in Rancher and shares it through an approved channel (cluster console runbook Give a new person their first sign-in password), and Rancher asks the person to change it. Switching it off turns the Rancher user off; it is not deleted. Both need `[clusterops]` with `dry_run_only = false` and a key that may call Rancher's `/v3` user endpoints (4.3); turning access off needs the console's high-risk right. Each switch is recorded in the console's change history.

Every save, test and turn-on is in the audit log (Administration, Audit log) with the setting's path, never with the secret.

### 4.6 OneDrive import: what IT adds to the Entra application

The Datasets page can copy files from a person's own OneDrive. It uses the Entra application already registered for sign-in (4.5); no second application and no new secret. IT makes three changes to that application registration:

1. **API permissions, Add a permission, Microsoft Graph, Delegated permissions: `Files.Read`.** Delegated means the studio reads only the files of the person who is signed in and connected, and only while their permission lasts. `offline_access` is asked for at the same time so the studio can copy a large folder after the person leaves the page; it needs no separate entry. Do not add `Files.Read.All`, `Sites.Read.All` or any application permission.
2. **Authentication, Web, Redirect URIs: add `<public_url>/api/datasets/onedrive/callback`** (for rivo, `https://rivo.race.reva.edu.in/api/datasets/onedrive/callback`), next to the sign-in redirect URI that is already there.
3. **API permissions: Grant admin consent for REVA.** Without it each person sees Microsoft's consent screen, or is refused if the tenant does not allow user consent.

Then the operator turns it on (RUNBOOK 11.4). What the studio keeps and for how long:

- Each person chooses **Connect OneDrive** themselves; nobody is connected by default. The sign-in uses PKCE and a one-time state bound to that person, valid for ten minutes.
- The refresh token Microsoft returns is sealed in the secret store (`studio_secrets`, AES-256-GCM, section 8.1 of ARCHITECTURE) as `datasets.onedrive.<user id>`, replaced each time it is used, and deleted when the person presses **Disconnect OneDrive** or Microsoft refuses it. Access tokens are never stored.
- Copies become private datasets in the person's own storage, within their limit. The studio never writes to OneDrive.
- Revoking: removing the person's consent in Entra, a password reset, or 90 days without use ends the studio's access; removing `Files.Read` or the consent ends it for everyone.

### 4.7 Kaggle: what IT allows

Kaggle has no college-wide application to register. Each person who wants it connects their own Kaggle account on the Datasets page by pasting the `kaggle.json` file Kaggle gives them (kaggle.com, Settings, API, Create New Token). IT only allows outbound HTTPS from the host to `www.kaggle.com` and `storage.googleapis.com` (3.2).

What the studio sends and keeps:

- The person's Kaggle username, and their API key sealed in the secret store as `kaggle.key.<user id>` (AES-256-GCM, as for OneDrive). The key is checked with Kaggle once when it is saved and is never shown again. **Disconnect Kaggle** deletes it.
- Imported datasets become private datasets in the person's own storage, within their limit, with the Kaggle address as their source and Kaggle's licence name. Nothing is sent to Kaggle for an import except the search words and the dataset name.
- **Run on Kaggle GPU** sends the person's notebook, as a private notebook in their own Kaggle account, and names the Kaggle datasets it uses. Their notebook and any data in it leave the college. The page says so and the person must tick a box to confirm before each run. GPU time comes from the person's own weekly Kaggle quota, not from the college.
- Output pulled back from Kaggle (at most `max_output_mib` per run, 1 GiB by default) is kept in the file store under `kaggle/runs/` and put in the notebook's `kaggle-output/` folder.
- An administrator turns Kaggle import off, or chooses who may run on Kaggle GPU (researchers, students, both or nobody), on **Administration, Features** (RUNBOOK 11.6). The server refuses the turned-off parts with 403.

## 5. Data held and retention

### 5.1 The database

All of it sits in one PostgreSQL database, `reva_studio`. Table names carry the owning plugin's prefix. Tables on `main` (migrations 0001 to 0040) in groups:

| Group | Tables | Personal data | Kept for |
|---|---|---|---|
| People and sign-in | `users`, `oidc_identities`, `local_accounts`, `sessions`, `sign_in_attempts` | Display name, e-mail, the provider's subject identifier, local user name and password hash, the time of the last sign-in and the time a person was disabled (`users.signed_in_at`, `users.disabled_at`, migration 0030). Sessions hold a hash of the cookie. Sign-in attempts hold a one-time nonce and PKCE verifier | Users, identities, accounts: no deletion exists in the software, so indefinitely. Sessions: 12 hour life; the job runner deletes expired rows every hour, in batches of 500. Sign-in attempts: removed when used |
| Roles | `roles`, `role_permissions`, `role_assignments`, `role_changes` | Who holds which role and who changed it, when (user ids) | Indefinitely, by design: `role_changes` is a history |
| Class lists | `people_cohorts`, `people_enrolments` | **Roll number, name and e-mail address of every enrolled student**, per batch | Indefinitely. The database deletes a batch's enrolments with the batch, but the software never deletes a batch or an enrolment (the People store has no delete). No expiry |
| Labs | `labs_labs`, `labs_versions`, `labs_class_slots`, `labs_assignments` | Creator's user id; lab text. Published versions are immutable | Indefinitely |
| Lab library | `labs_library_uploads`, `labs_library_labs`, `labs_library_versions` (migration 0039) | The user id of the administrator who uploaded a library bundle, the bundle's file name, lab titles and manifests, and content hashes. `labs_labs.library_id` and `library_version` record which library lab a faculty copy came from | Indefinitely; each upload and library version is kept as the record of what was offered |
| Notebook versions | `notebooks_versions` (migration 0037) | Student id, lab id, why the copy was saved (by hand, at submission, at the end of a session, before a restore), an optional note of up to 200 characters, and the notebook file's name, size and hash. The notebook itself is in the file store | The newest 20 versions per student and lab; older ones and their files are deleted when a new version is saved |
| Grading and results | `grading_assignments`, `grading_submissions`, `grading_checks`, `grading_overrides`, `grading_extensions` | Student id, scores, per-check results, the reviewer who changed a score and why, free-text reasons for extensions | Indefinitely. These are assessment records; the university's rule decides the period **[verify]** |
| Model gateway | `gateway_usage`, `gateway_usage_daily`, `gateway_budgets`, `gateway_budget_spend`, `gateway_budget_changes`, `gateway_lab_tokens`, `gateway_access_keys`, `gateway_key_settings`, `gateway_key_role_budgets`, `gateway_key_usage_daily`, `gateway_class_answer_lengths`, `gateway_user_caps`, `gateway_labs`, `gateway_settings` | Per request: user id, where the request came from (chat, playground, lab, access key, embeddings), access key id, lab, model, outcome, token counts, timings. Daily token totals per person. Token budgets, each person's spend against them, and who changed a budget and why (migration 0042). **No prompt or answer text.** Lab tokens and personal access keys (migration 0023: name, expiry, last use; migration 0092: who revoked a key and why, the rules for keys, each role's daily key budget, and daily requests and tokens for each key) are stored as hashes with an expiry. The answer length of a live class session | Single requests: 180 days by default (Features: Keep each model request for, 30 to 730 days), deleted by the `gateway.prune_usage` job. Daily totals, budgets and the budget change log: indefinitely |
| GPU hour requests | `people_compute_requests`, `people_compute_charges`, `people_compute_charge_parts` | Student id, the minutes and GPU size asked for, the **free-text reason**, who endorsed and who decided, the decision note, minutes charged per booking (migrations 0024 and 0029), and which approved requests each charge drew its minutes from (migration 0035) | Indefinitely. No clean-up job |
| Notifications | `notifications_preferences`, `notifications_deliveries`, `notifications_templates`, `notifications_due_soon` | Recipient id and name, e-mail address or Teams channel, quiet hours, time zone, the message facts and subject, errors | Indefinitely. No clean-up job |
| Booking | `booking_slices`, `booking_bookings`, `booking_transitions`, `booking_loans`, `booking_lending_switches`, `booking_drift`, `booking_reconciliations`, `booking_aidaptiv` (migration 0043) | User id, when and which GPU slice, check-in and end times, minutes used. For an aiDAPTIV booking: the person's Rancher user id and cluster user name, the pod and offload drive it used, and when it started and stopped | Indefinitely; an aiDAPTIV row goes with its booking |
| Fine-tune and queue | `finetune_runs`, `finetune_run_metrics`, `finetune_run_artefacts`, `finetune_datasets`, `finetune_lab_windows`, `queue_jobs`, `queue_windows`, `queue_admission_lease` | Owner id, run and job names, base model, dataset names, commands and job specifications (`jsonb`), reasons for windows, decisions. `finetune_datasets` (migration 0033) holds the **text of the small training sets** students and researchers upload for class fine-tuning, with their owner id. `finetune_lab_windows` (migration 0033) records which faculty member opened a class fine-tuning window for a batch, and when. Migration 0047 adds to `finetune_runs` the engine (standard or aiDAPTIV) and, for an aiDAPTIV run, the SSD offload drive it used. `queue_admission_lease` (migration 0036) holds one row naming the host instance that admits queued jobs, and until when; no personal data | Indefinitely. A person's `finetune_datasets` rows go when their user row is deleted. The admission lease row is replaced every few seconds |
| Datasets | `datasets_entries`, `datasets_versions`, `datasets_batches`, `datasets_in_notebooks`, `datasets_audit`, `datasets_uploads`, `datasets_people`, `datasets_storage_requests`, `datasets_onedrive_links`, `datasets_onedrive_pending`, `datasets_onedrive_imports` (migration 0038), `datasets_syncs`, `datasets_in_aidaptiv` (migration 0049) | Owner id, dataset names, descriptions, sources and licences, whether a dataset holds personal data, who hid a dataset and why, storage requests with their free-text reason and decision, the display name on a connected OneDrive, the names of OneDrive files copied, where each version is copied on the cluster and why a copy failed, who marked a dataset for aiDAPTIV. `queue_jobs.datasets` lists the datasets a job used | Indefinitely, until the owner deletes a dataset (its versions, notebook choices and audit rows go with it). Unfinished uploads are removed after a day; OneDrive sign-in attempts after ten minutes |
| Kaggle | `kaggle_accounts`, `kaggle_imports`, `kaggle_runs`, `kaggle_run_files` (migration 0042) | Owner id, Kaggle user name, the Kaggle datasets imported and their licence, the labs run on Kaggle with the Kaggle notebook address, status and failure message, the names of output files pulled back. The API key itself is in `studio_secrets` | Indefinitely. Deleting a dataset leaves the import row without its dataset. **Disconnect Kaggle** deletes the account row and the key, not the history |
| Researchers' own models | `models_entries`, `models_files`, `models_engines`, `models_requests`, `models_events` (migration 0045) | Owner id, model names and Hugging Face repositories, file names and sizes, which booking ran a private model and when, requests to share a model with their free-text source, licence and reason, the admin's decision note, and a history of every step and who took it. A researcher's Hugging Face token is sealed in `studio_secrets` as `models.hf_token.<user id>`, and each private engine's key as `models.engine.<engine id>` | Indefinitely, until the owner deletes the model (its files, engines and history go with it). A model with a share request still open cannot be deleted |
| Cluster console | `clusterops_actions`, `clusterops_runbook_runs`, `clusterops_serving_changes` | Which admin did what on which target and why, with the state before and after | Indefinitely; this is the record of cluster changes made through Studio |
| Model uploads | `clusterops_model_uploads`, `clusterops_model_copies` | Which admin uploaded which model folder, how much has arrived, the model check, and each copy to a GPU server | Indefinitely. The files themselves are under `upload_dir` until an admin discards the upload on Model files |
| Audit | `audit_events` | Actor id, method, path, status, request id, time of every change made through the API. Request bodies are not stored | Indefinitely. No clean-up job |
| Administration | `admin_settings`, `admin_model_switches`, `monitoring_alerts`, `monitoring_rule_checks`, `studio_settings`, `studio_secrets`, `studio_feature_changes` | User ids of who changed a setting or acknowledged an alert. `studio_settings` holds the values saved from the settings screens. `studio_secrets` holds secrets saved from the screens, sealed (encrypted), with who set them and when (migration 0032). `studio_feature_changes` (migration 0040) holds one row per changed field on the Features screen: the feature, the field, the value before and after, who changed it and when | Indefinitely |
| Work queue | `jobs` | The payload of each background job (ids and facts), attempts and errors | Indefinitely: finished jobs are not pruned |
| Extensions | `extension_installations`, `extension_values`, `extension_deliveries`, `extension_schedule_runs` | Whatever an extension stores in its key-value space, and the text of each event sent to it | Indefinitely; delivered rows are not pruned |

### 5.2 Outside the database

| Where | What | Personal data | Kept for |
|---|---|---|---|
| File store (`[blobs] root`) | Lab bundles, submitted notebooks and the executed copies. A submitted notebook contains whatever the student wrote, including any prompts typed in it | Yes: student work | Indefinitely. Nothing deletes a file |
| Dataset library (`[datasets] root` on rivo, copied to the `studio-datasets` claim) | Every version of every dataset people add or copy from OneDrive | Yes, in datasets marked as personal data, which stay private to their owner; possibly in others | Until the owner deletes the dataset; the cluster copy is removed with it. Not in `studio-backup`: the rivo folder and the cluster copy (two Longhorn replicas, seven daily snapshots) are the two copies (RUNBOOK 9.10) |
| aiDAPTIV dataset folder (`studio/` on the `finetune-datasets` claim, `worker-1`) | The newest version of Shared (REVA) datasets and of shared datasets marked for aiDAPTIV; never private or hidden ones | Not in private datasets, which never go there; possibly in shared ones | Until the dataset is deleted, hidden or unmarked |
| File store, `kaggle/runs/` | Output files and the log of each Kaggle run whose output a person pulled back | Whatever the person's notebook wrote | Until the next pull of the same run replaces them; not pruned otherwise |
| Researchers' model library (`[models] root`, the `researcher-models` claim) | Model files researchers download from Hugging Face or upload, one folder per owner and model. Approved models are copied to the shared models folder of the tier (`/mnt/reva-data/models/<name>` on `worker-1` for researchers) | Whatever the model files hold; usually none | Until the owner deletes the model. A shared copy stays until an admin removes it in the cluster console. Not in `studio-backup` **[verify with MiPhi]** |
| Backups (`$base/backups`) | One `.tar` per night, mode 0600: the whole database, the whole file store, `studio.toml`, every file in the secrets directory, a manifest | Everything above, and every secret | The newest 14 archives, then the oldest is deleted (section 6). Copies made elsewhere by hand are kept as long as someone keeps them |
| Notebook pilot (when installed) | One Docker volume per student for their home folder, the hub's own small database, and a cache of unpacked lab bundles | Student work and user names | Indefinitely. Not part of `studio-backup` |
| Logs | `journalctl --user -u studio-server.service`: JSON lines, request id, method and path, errors. No secret or cookie reaches the log (tested). Retention is journald's, trimmed by hand with `journalctl --vacuum-size` | Paths; no bodies | Until journald's limit or an operator vacuums **[verify the host's limit]** |
| nginx logs | Client address, time, path, status | **Client addresses** | The host's log rotation **[verify]** |
| MiPhi's cluster | Prompts that pass through the router, engine and cache logs, Longhorn volumes of researcher homes | Possibly prompt text | Not known to us: MiPhi to say **[verify]** |

### 5.3 What the numbers in the design say, and what is true

- [ARCHITECTURE.md](ARCHITECTURE.md) section 9 says prompt text is kept for 30 days. On `main` Studio keeps no prompt text at all (the gateway writes counts and timings; chat has no store), so there is nothing to expire. The admin screen used to have a "prompt retention days" setting that did nothing; it has been removed, so say "prompts are not stored" in the privacy notice.
- No table has a retention job. Deleting a person's rows, or purging old rows, is a manual SQL task today. A leaver and erasure procedure, and a retention period per group above, are needed from the university **[verify]**.
- Backups hold personal data and every secret: keep the backup directory at mode 0700 (the unit already sets umask 0077, and each archive is written at mode 0600) and treat any off-host copy the same way.

## 6. Backup and restore rehearsal

Procedure in [RUNBOOK.md](RUNBOOK.md) sections 3 to 5. Summary for IT:

| Item | State |
|---|---|
| Schedule | `studio-backup.timer`, every night at 02:30 local time, `Persistent=true` (runs at next start if the host was off). Installed by a manual step, repeated after upgrades that change the units: confirm with `systemctl --user list-timers studio-backup.timer` |
| Method | `studio-backup backup`: one consistent `pg_dump` taken while the service runs, plus every file in the file store, plus `studio.toml` and every file in the secrets directory, plus `manifest.json` (time, migration version, row count of every table, a SHA-256 of every file) |
| Where | `$base/backups/studio-backup-<UTC time>.tar`, newest 14 kept |
| Off-host copy | Not automated. The runbook says to `rsync` the directory to another machine. Without it a lost disk loses data and backups together. Who does this, how often, and where to: **[verify]** |
| Take one before every upgrade | `systemctl --user start studio-backup.service` |
| Not in the archive | The notebook pilot's volumes and hub database, nginx and TLS configuration, and any secret kept outside the secrets directory. Copy these by hand at each change. The archive does hold `studio.toml` and the secrets directory, but on the same host, so keep a sealed off-host copy of secrets that cannot be re-issued |
| Restore | `studio-backup restore` into a new, empty database and empty directories (file store, configuration, secrets). It checks every checksum and every table's row count against the manifest and refuses to write over data. Then swap in as in the runbook 4.2 |
| Restore rehearsal | `restore-rehearsal.sh`: restores the newest archive into a scratch database and directory, starts a second server on loopback ports 18787 and 19464 with notifications removed so no mail is sent, waits for `/readyz`, compares row counts, and deletes everything, pass or fail. Prints `Restore rehearsal passed` or `Restore rehearsal FAILED`. Run after the first backup, monthly, and after every upgrade. It is run by hand, not by a timer; the date and result of the last run are **[verify]** |
| What a restore loses | Anything written after the archive was made, so up to 24 hours. Files uploaded since are listed in the database but missing; people re-upload |

Recommended, not built: a monthly timer for the rehearsal with a failed run raising a visible alert, and a nightly off-host copy.

## 7. The production `studio.toml`

Below is the whole file for production with every plugin, including those that are not enabled on the development host yet. The development host runs the first part of it: the core plugins, `access`, `clusterops` (dry run), `notebooks` (browser only). Plugins that need images or decisions that do not exist yet are marked **off until**.

`__BASE__` stands for the install base directory. On the no-root layout it is `$HOME/reva-studio`; secrets go under `__BASE__/secrets` (mode 0700). Every value in angle brackets, and every `example.org` host, is a placeholder IT or MiPhi must supply. Validate any edit with `studio-server --check-config` before restarting: it parses the file as startup does, builds every adapter the file enables, and checks every secret file is present and not world-readable, without touching the database.

Unknown keys are rejected with the key's name (most sections use `deny_unknown_fields`), so a typo cannot silently turn a setting off.

```toml
[server]
listen = "127.0.0.1:8787"
metrics_listen = "127.0.0.1:9464"
public_url = "https://studio.example.org"
web_dir = "__BASE__/current/web"

[database]
url_file = "__BASE__/config/database_url"
max_connections = 10

[secret_store]
key_file = "__BASE__/config/secret_store.key"

[emergency_admin]
username = "studio.emergency"
password_file = "__BASE__/secrets/emergency_admin_password"

[identity]
adapter = "oidc"
issuer = "https://login.microsoftonline.com/<TENANT_ID>/v2.0"
client_id = "<APPLICATION_CLIENT_ID>"
client_secret_file = "__BASE__/secrets/oidc_client_secret"
access_contact = "<SUPPORT_CONTACT>"

[inference]
adapter = "vllm_router"
endpoint = "https://aistudio.reva.edu.in/student/v1"
token_file = "__BASE__/secrets/router_token"
default_model = "Llama-3.2-1B-Instruct"
embedding_models = ["bge-small-en-v1.5"]

[inference.researcher]
endpoint = "https://aistudio.reva.edu.in/researcher/v1"
token_file = "__BASE__/secrets/router_token"

[metrics]
adapter = "prometheus"
endpoint = "https://aistudio.reva.edu.in/k8s/clusters/local/api/v1/namespaces/cattle-monitoring-system/services/http:rancher-monitoring-prometheus:9090/proxy"
token_file = "__BASE__/secrets/metrics_token"

[blobs]
adapter = "directory"
root = "<FILE_STORE_DIRECTORY>"

[monitoring]
gpus = [
    { node = "worker-2", index = 0 },
    { node = "worker-2", index = 1 },
    { node = "worker-1", index = 0, mig_instance = 1 },
    { node = "worker-1", index = 0, mig_instance = 2 },
    { node = "worker-1", index = 1, mig_instance = 1 },
    { node = "worker-1", index = 1, mig_instance = 2 },
]

[plugins]
enabled = [
    "access", "admin", "chat", "labs", "gateway", "monitoring",
    "notifications", "people", "releases",
    "clusterops", "notebooks",
    "grading", "booking", "finetune", "queue", "datasets",
]

[notifications.smtp]
host = "<SMTP_HOST>"
port = 587
security = "starttls"
sender = "REVA AI Studio <ai-studio@example.org>"

[notifications.smtp.credentials]
username = "<SMTP_USER>"
password_file = "__BASE__/secrets/smtp_password"

[[notifications.teams]]
channel = "ai-lab"
webhook_file = "__BASE__/secrets/teams_ai_lab_webhook"

[compute]
adapter = "kubernetes"
base_url = "https://aistudio.reva.edu.in"
kubernetes_path = "/k8s/clusters/local/"
token_file = "__BASE__/secrets/compute_token"
namespaces = ["reva-finetune", "reva-sessions"]
gpu_resources = ["nvidia.com/gpu", "nvidia.com/mig-2g.48gb"]

[grading]
adapter = "docker"
image = "registry.example.org/reva/notebook-grader:<TAG>"

[grants]
adapter = "fake"
student_minutes = 600
researcher_minutes = 1200

[booking]
utc_offset = "+05:30"
days_ahead = 3
reconcile_namespaces = ["reva-sessions"]
slices = [
    { id = "R1", node = "worker-1", gpu = 0, mig_instance = 1, size_gb = 48, pool = "researcher", resource = "nvidia.com/mig-2g.48gb", purpose = "Researcher sessions", bookable = true },
]

[booking.researcher]
opens_hour = 8
closes_hour = 20
slot_hours = 4

[booking.sessions]
namespace = "reva-sessions"
image = "registry.example.org/reva/gpu-session:<TAG>"
command = ["start-session"]
memory_mib = 16384
stop_grace_seconds = 120

[booking.aidaptiv]
enabled = false

[finetune]
namespace = "reva-finetune"
trainer_image = "registry.example.org/reva/trainer:<TAG>"
trainer_command = ["python", "-m", "reva_train"]
artefact_root = "/artefacts/finetune"
memory_mib = 16384
models = [
    { id = "Qwen/Qwen2.5-0.5B", label = "Qwen2.5 0.5B", parameters_millions = 494 },
]

[finetune.aidaptiv]
enabled = false
image = "registry.example.org/miphi/aidaptiv:<TAG>"
local_queue = "researcher-jobs"
gpu_resource = "nvidia.com/mig-2g.48gb"
node_selector = "reva.miphi.ai/workload=researcher"
memory_mib = 131072
max_hours = 72
slice_memory_gib = 48

[queue]
namespace = "reva-finetune"
local_queue = "researcher-jobs"
gpu_resource = "nvidia.com/mig-2g.48gb"
pool_shares = 4
memory_mib = 65536
checkpoint_root = "/checkpoints"
checkpoint_claim = "researcher-checkpoints"
max_run_hours = 72
utc_offset = "+05:30"
images = ["registry.example.org/reva/pytorch:<TAG>"]

[clusterops]
api_url = "https://aistudio.reva.edu.in/k8s/clusters/local"
rancher_url = "https://aistudio.reva.edu.in"
rancher_cluster = "local"
token_file = "__BASE__/secrets/console_token"
dry_run_only = true
pool_label = "reva.miphi.ai/workload"
gpu_resources = ["nvidia.com/gpu", "nvidia.com/mig-2g.48gb"]
watched_namespaces = ["reva-inference", "reva-finetune", "reva-sessions"]
alertmanager = "cattle-monitoring-system/rancher-monitoring-alertmanager:9093"
prometheus = "cattle-monitoring-system/rancher-monitoring-prometheus:9090"
grafana_url = "<GRAFANA_ADDRESS>"
session_host = "10.37.0.16"
session_port = 32222

[clusterops.serving]
tiers = ["student", "researcher"]
data_dir = "/mnt/reva-data"
helper_image = "ghcr.io/ayeed-xec/reva-helper:<VERSION>@sha256:<DIGEST>"
upload_dir = "/var/lib/reva-studio/model-uploads"
max_upload_gib = 500
gpu_memory_gib = 96

[datasets]
root = "/var/lib/reva-studio/datasets"
claim = "studio-datasets"
aidaptiv_claim = "finetune-datasets"
student_quota_gib = 2
researcher_quota_gib = 50
max_file_gib = 10

[datasets.onedrive]

[models]
root = "/var/lib/reva-studio/models"
claim = "researcher-models"
namespace = "reva-finetune"
engine_image = "vllm/vllm-openai:<TAG>"
copy_image = "registry.example.org/reva/helper:<TAG>"
quota_gib = 200
max_model_gib = 60
share_gib = 48

[[models.publish]]
tier = "researcher"
node = "worker-1"
claim = "finetune-models"
serving_root = "/data/models"

[notebooks]
browser_assets = "__BASE__/current/jupyterlite"
server_origin = "https://notebooks.example.org"

[notebooks.hub]
url = "https://notebooks.example.org/"
token_file = "__BASE__/secrets/hub_token"

[extensions]
secret_file = "__BASE__/secrets/extension_installation_secret"
schedule_utc_offset_minutes = 330

[[extensions.signing_keys]]
kid = "<KEY_ID>"
seed_file = "__BASE__/secrets/extension_signing_seed"
```

### 7.1 Key by key

**`[server]`**

| Key | Meaning |
|---|---|
| `listen` | Address and port of the web app and API. Keep on loopback; nginx is the only public listener. `8787` is what `deploy/rivo` uses |
| `metrics_listen` | Address and port of `/metrics`, no sign-in. Loopback only; if Prometheus is to scrape it, put a protected route in front |
| `public_url` | The address people type. Sets the OIDC redirect (`<public_url>/api/auth/oidc/callback`, register this in Entra) and the cookie host. Production value differs from rivo's; a wrong value breaks sign-in |
| `web_dir` | Folder with the built web app. Optional; unset serves no pages |

**`[database]`**

| Key | Meaning |
|---|---|
| `url_file` | File holding the full connection URL, including the password. Written by `postgres-setup.sh`. Secret |
| `max_connections` | Connection pool size, default 10 |

**`[secret_store]`** (optional)

| Key | Meaning |
|---|---|
| `key_file` | The key that seals secrets saved from the admin screens. Default: `secret_store.key` next to `studio.toml`. Created at mode 0600 on first start; never edit it. Back it up with the database (section 4.1) |

**`[emergency_admin]`** (optional, strongly advised in production)

| Key | Meaning |
|---|---|
| `username` | A local Admin account the server creates if it is missing. It can sign in with a password even while single sign-on is on. Choose a name no other account uses: the server refuses to start if the name belongs to an account it did not create as the emergency administrator. Wrong passwords pause it for 15 minutes only for the address that sent them (nginx passes the address in `X-Real-IP`) |
| `password_file` | Its password, at least 12 characters, mode 0600 |

Only `[server]`, `[database]`, `[blobs]`, `[secret_store]` and `[emergency_admin]` are needed to start. `[identity]`, `[inference]`, `[metrics]` and the cluster addresses and tokens may be left out and set in **Administration, Sign-in** and **Administration, Connections**. Every section below still loads from the file as before; for sign-in and the four connections, a value saved in the studio wins over the file.

**`[identity]`** has two shapes and a choice of exactly one.

| Key | Meaning |
|---|---|
| `adapter = "oidc"` | Production sign-in through Entra ID. The alternative `"local"` (development host) lists `[[identity.accounts]]` with `username`, `display_name`, `persona`, `password_file` |
| `issuer` | Must be `https`. Entra's v2 issuer for REVA's tenant |
| `client_id`, `client_secret_file` | The application IT registers in the same Entra tenant Rancher uses. Redirect URI: `<public_url>/api/auth/oidc/callback`. No `groups` claim is needed |
| `access_contact` | Shown to a person who is refused sign-in: "Contact ... to be given access" |
| `[identity.groups]` | Optional; leave it out on rivo and in production (see 4.5). Used only while no group is mapped on Administration, Sign-in. When set: Entra group object id to role key (`admin`, `faculty`, `student`, `researcher`), a person in several groups gets every mapped role, a person in no mapped group gets the default role, and too many groups in the token (overage) is refused too. Removing the map later keeps everyone's current roles: at the next start they become studio roles an admin can change |

No local fallback exists in production: if Entra is unreachable no one can sign in. Recovery is a config change to `adapter = "local"` with one admin account, then back; see section 10.

**`[inference]`**

| Key | Meaning |
|---|---|
| `adapter` | `vllm_router` for MiPhi's router, `fake` for tests only |
| `endpoint` | The student router base URL (`/student/v1`). Everyone reaches its models |
| `token_file` | The router key (a Rancher API key). Secret |
| `default_model` | Model Chat selects first. Set it explicitly rather than rely on the router's list order |
| `embedding_models` | Models that are embedders, so they are not offered for chat. The router does not report a model's task. The lists of `[inference]` and `[inference.researcher]` apply to both tiers, and well-known embedder names (`bge-`, `e5-`, `gte-`, `all-minilm`, `all-mpnet`, or `embed` anywhere) are recognised without being listed |
| `[inference.researcher]` | Optional. `endpoint` (the researcher router base URL, `/researcher/v1`), `token_file` (its key; the same file as the student router's is fine when one Rancher user holds both tier roles) and `embedding_models`. People holding the permission `gateway.use_research_models` (the built-in Researcher role) reach these models too, through the Playground, signed-in calls and their access keys; lab tokens stay on the student tier. Without this table the researcher tier is the student router, so researchers see the student models only. `--check-config` reads both token files and refuses a plain `http` endpoint |

**`[metrics]`**

| Key | Meaning |
|---|---|
| `adapter` | `prometheus` or `fake` |
| `endpoint` | Prometheus through the Rancher service proxy, on `https`. Plain `http` is refused at start unless the address is on this machine, because the key travels with every query (finding L3 in [SECURITY_REVIEW.md](SECURITY_REVIEW.md)) |
| `token_file` | Rancher API key. Secret |

**`[blobs]`**: `adapter = "directory"` and `root`, a directory only the service user (and, for server notebooks, group `reva-studio`) can read. Holds bundles, submissions and executed notebooks. Not part of the database; included in the backup. `fake` is for tests.

**`[monitoring]`**: `gpus` lists the units the monitoring screen draws, by `node`, `index`, and `mig_instance` when the GPU is divided. Values above are the layout in ARCHITECTURE section 6.1 and the MIG instance ids are not confirmed **[verify]**.

**`[plugins]`**: `enabled` is the list of plugins that are *available*. A plugin not listed has no routes and no screens. The core nine (`access`, `admin`, `chat`, `labs`, `gateway`, `monitoring`, `notifications`, `people`, `releases`) need no section of their own beyond the ones above; "core" here means only that, not that they cannot be switched off (see below). The others each need the section of the same name; startup stops with "enables plugin X, which needs a [X] section" if it is missing.

**`studio.toml` and the Features screen.** An administrator turns available plugins on and off, and sets their rules, on **Administration → Features** (`/admin/settings/features`, permission `settings.features`, held by the built-in Admin role). The two never disagree about who wins:

- `studio.toml` decides what is **available**. A plugin missing from `enabled` (or, for add-ons, a missing `[extensions]` section) never appears on the screen, whatever the database says.
- The screen decides whether an available plugin is **on or off**, and its rules. Every plugin starts on. A switch takes effect at once, with no restart, and stays across restarts.
- `access`, `admin`, `people` and `releases` show as **Always on** and cannot be switched off: sign-in, roles, settings, the audit log and the people directory depend on them. Sign-in and the settings pages themselves belong to the host and are never switchable.

While a plugin is off its menu entries disappear and `/api/auth/me` no longer lists its permissions; its pages and API answer 403 with code `feature_off` ("This feature is turned off by your administrator."); its background jobs stop being picked up, except the few that wind work down (booking still ends sessions on time); its event handlers are skipped. Running work is not killed: a GPU session that is running keeps its booking, a fine-tuning run that is training finishes. Jobs that were waiting run once the plugin is back on. The screen lists running work and asks before it switches such a plugin off.

Each change is stored in the `studio_settings` table in the row named `features.<plugin>` (`{"on": bool, "policy": {...}}`), is written to the audit log as the `PUT /api/settings/features/<plugin>` request, and gets one row per changed field in `studio_feature_changes` (who, when, before, after). Recovery after a mistaken switch-off is in [RUNBOOK.md](RUNBOOK.md) section 11.5.

Rules on the screen today: **GPU booking**, "Researchers can book aiDAPTIV sessions" (off by default); **Fine-tuning**, "Batches that may use class fine-tuning" (every batch, or a chosen list); **Add-ons**, "Who adds add-ons" (only administrators by default, or faculty after an administrator approves, or faculty without approval, which approves only the permissions that faculty member already holds).

| Plugin | Needs | State on the development host | Off until |
|---|---|---|---|
| `clusterops` | `[clusterops]` | on, `dry_run_only = true` | A scoped Rancher key and a decision on what Studio may change (4.3) |
| `notebooks` | `[notebooks]` | on, browser mode | For server notebooks: `[notebooks.hub]` and `server_origin`, a host name from IT, a hub |
| `grading` | `[grading]` | off | The grader image exists and Docker is available to the service user. Finding H2 in [SECURITY_REVIEW.md](SECURITY_REVIEW.md) (a notebook forging its own report) is fixed: the checks run outside the student's kernel (PR #35) |
| `booking` | `[booking]`, `[grants]`, `[compute]` | off | The MIG instance ids of the researcher slices; the session image |
| `finetune` | `[finetune]`, `[compute]` | off | A non-root trainer image and a place for artefacts |
| `queue` | `[queue]`, `[compute]` | off | Kueue installed on the cluster, the allowed images, a checkpoint volume |

**`[notifications]`**: absent means nothing is sent anywhere. `[notifications.smtp]`: `host`, `port`, `security` (`starttls`, `tls`, or `none`), `sender` (a mailbox like `Name <address>`), optional `credentials` with `username` and `password_file`. `[[notifications.teams]]`: one entry per channel, `channel` (a name people see) and `webhook_file` (an `https` address Teams gave). Duplicate channel names are refused.

**`[compute]`** (Kubernetes access for booking, fine-tune, queue)

| Key | Meaning |
|---|---|
| `adapter` | `kubernetes` or `fake` |
| `base_url`, `kubernetes_path` | Rancher front door and the cluster's proxy path |
| `token_file` | Rancher API key. Secret |
| `namespaces` | The only namespaces Studio will create or delete workloads in. A request for any other namespace never leaves Studio |
| `gpu_namespaces` | Optional. More namespaces whose running pods hold GPUs, such as `reva-inference`. Studio only reads them, to count GPUs in use. Studio never lists pods across the whole cluster: it reads `namespaces`, these, the booking `reconcile_namespaces` and the queue `namespace`. A namespace the key may not read is named on the GPU allocation page instead of stopping the check |
| `gpu_resources` | Resource names counted as GPUs |

**`[grading]`**: `adapter = "docker"` runs each submission in a container on the Studio host; `image` is the grader image (name and tag). `fake` scores nothing and is for tests. Needs Docker access for the service user (4.2).

**`[grants]`**: `approved` is the live adapter and takes no other setting. Students and researchers start with no hours, ask for them on **Ask for GPU time**, and book against what an administrator approves; the balance is kept in the database. `fake` gives every person a fixed allowance of `student_minutes` and `researcher_minutes` and is for trials only.

**`[booking]`**

| Key | Meaning |
|---|---|
| `utc_offset` | Time zone for opening hours, such as `+05:30` |
| `days_ahead` | How far ahead people can book |
| `[booking.researcher]` | `opens_hour`, `closes_hour` (local hours) and `slot_hours`. Only researchers book; students fine-tune in the class pool |
| `slices` | The bookable units: `id`, `node`, `gpu`, `mig_instance`, `size_gb`, `pool`, `resource` (the Kubernetes resource name the device plugin advertises), `purpose`, `bookable`. A unit the cluster does not advertise shows as drift |
| `[booking.sessions]` | What a booking starts: `namespace`, `image`, `command`, `memory_mib`, `stop_grace_seconds` (time to save work before a stop) |
| `[booking.aidaptiv]` | `enabled` (default `false`) lets researchers with cluster access book a MiPhi aiDAPTIV session instead of a plain GPU session, once the **Researchers can book aiDAPTIV sessions** switch on **Administration, Features** is also on. `stop_grace_seconds` (default 30) is the time an aiDAPTIV pod gets to stop. Needs `[clusterops]`. Setup in RUNBOOK 9.11 |
| `reconcile_namespaces` | Where Studio looks for workloads that hold a slice without a booking. A namespace the compute key may not read is listed on the GPU allocation page, and the check goes on with the others |

**`[finetune]`**: `namespace`, `trainer_image` and `trainer_command` (must run as a non-root user, no added capabilities), `artefact_root` (where runs write adapters and checkpoints), `memory_mib`, and `models`, the base models people can choose. `[finetune.student_pool]` turns on class fine-tuning for students: `node`, `slice_resource` and `slices` (the MIG instances), `slice_memory_gib`, `budget_gib` (the most one run may need), `runs_per_slice`, `run_minutes`, `max_steps`, `daily_minutes`, `runner_command`, `runner_memory_mib`, `dataset_max_kib`, `utc_offset` and `models` (ids from `models`). It needs `artefact_claim`. Setup and rollback are in RUNBOOK 9.8.

**`[finetune.aidaptiv]`** lets researchers run fine-tunes on MiPhi's aiDAPTIV engine (a GPU share plus SSD offload), for models too large for a plain GPU booking. `enabled` (default `false`), `image` (MiPhi's aiDAPTIV image, pulled `IfNotPresent`), `local_queue` (the Kueue queue, `researcher-jobs`), `gpu_resource` (`nvidia.com/mig-2g.48gb`), `node_selector` (`label=value`, `reva.miphi.ai/workload=researcher`), `memory_mib`, `max_hours` (the Job deadline, at most 168), `slice_memory_gib` (the GPU share's memory, used to suggest aiDAPTIV in the form), `device_checkpoint` (the kubelet device record on the node, default `/var/lib/kubelet/device-plugins/kubelet_internal_checkpoint`) and `program` (default `/usr/bin/miphiai`). `[finetune.aidaptiv.training]` holds the training defaults written into every run's settings: `precision_mode`, `weight_file_format`, `lr_scheduler`, `learning_rate`, `master_port`, `per_device_batch_size`, `total_batch_size`, `lora_target_modules`. It needs `[booking.aidaptiv] enabled = true` with `[clusterops]` (they share the four SSD offload drives) and `artefact_claim`, `datasets_claim` and `models_claim`. Setup and rollback are in RUNBOOK 9.14.

**`[queue]`**: `namespace`, `local_queue` (a Kueue queue), `gpu_resource`, `pool_shares` (how many shares the pool holds), `memory_mib`, `checkpoint_root` (where the checkpoint claim appears inside each job), `checkpoint_claim` (the volume claim in the queue namespace that holds checkpoints; each job sees only its own researcher's folder), `max_run_hours` (enforced as the Job deadline), `utc_offset`, `images` (the only images researchers may run).

**`[clusterops]`** (the cluster console)

| Key | Meaning |
|---|---|
| `api_url` | Kubernetes API through Rancher's proxy |
| `rancher_url`, `rancher_cluster` | Rancher's front door and the cluster id (`local`) for user and role calls |
| `token_file` | Rancher API key, used for both Kubernetes and Rancher calls. Secret |
| `dry_run_only` | `true`: the console shows plans and records them, changes nothing. `false`: it applies them, as the key allows. Required, no default |
| `pool_label` | Node label that names a node's group (student or researcher) |
| `gpu_resources` | Resource names counted as GPUs |
| `watched_namespaces` | Namespaces the console reads. Must include `reva-inference`, where models are served |
| `alertmanager`, `prometheus` | `namespace/service:port` reached through the proxy |
| `grafana_url` | Link shown on the monitoring page |
| `session_host`, `session_port` | The address and port researchers use for their SSH sessions, shown to them; Studio itself never connects to it. On rivo: `session_host = "10.37.0.16"`; `session_port` defaults to 32222 |
| `offload_dashboard` | Optional. The address of the Grafana NVMe Offload dashboard. Without it the console links to a Grafana search for it |
| `[clusterops.serving]` | `tiers`, `data_dir` (absolute folder for models on the GPU servers), `helper_image` (the `reva-helper` image, pinned by digest: downloads models, checks folder sizes and receives uploaded models), `upload_dir` (folder on the studio host where uploaded models wait before they are copied; leave it out to turn uploads off), `max_upload_gib` (largest upload, default 500), `gpu_memory_gib` (memory of one GPU, used to warn when a model will not fit; 96 for the RTX PRO 6000) |

**`[notebooks]`**: `browser_assets` is the folder with the in-browser notebook program that ships in the release. `server_origin` is the separate host name for notebook servers; without it, every lab runs in the browser even if a hub is configured (finding H1). `[notebooks.hub]`: `url` and `token_file` for the hub.

**`[datasets]`**: `root` is the folder on the host that holds every dataset (a local folder; RUNBOOK 9.10). `claim` (default `studio-datasets`) is the claim in `reva-finetune` that the studio copies every version to, mounted read-only into queued jobs; `""` turns the copy off and jobs then cannot use datasets. `aidaptiv_claim` (default `finetune-datasets`) is aiDAPTIV's dataset claim, which gets Shared (REVA) datasets and shared ones marked for aiDAPTIV under `studio/`; `""` turns it off. The two must differ. `aidaptiv_node` (default `worker-1`), `namespace` (default `reva-finetune`) and `helper_image` (default the pinned helper image) say where the copy Jobs run. Copies need `[compute]` and `public_url`. `student_quota_gib` (default 2) and `researcher_quota_gib` (default 50, for anyone with `datasets.store_more`) are each person's storage before extra is approved, until an admin changes them on **Administration, Features** (the screen wins from then on); `max_file_gib` (default 10) is the largest file. The nginx site allows uploads of up to 10 GB on `/api/datasets/uploads/`: raise both together. `[datasets.onedrive]` turns on OneDrive import (4.6); its optional `login_url` and `graph_url` are for tests only.

**`[kaggle]`**: optional; the plugin works without it. `max_output_mib` (default 1024) is the most output pulled back from one Kaggle run. `api_url` and `site_url` are for tests only. Turn the feature on with `"kaggle"` in `[plugins] enabled`; import needs `"datasets"` too, and Run on Kaggle GPU needs `"notebooks"`.
**`[models]`** (RUNBOOK 9.12): `root` is the folder on the host that holds researchers' own models (the `researcher-models` claim mounted there); `claim` is that claim's name in `namespace`, mounted read-only into a private engine. `engine_image` runs vLLM on the researcher's booked share; `engine_command` (default `["vllm", "serve"]`), `engine_port` (8000) and `engine_memory_mib` (32768) shape that pod. `copy_image` copies an approved model into the shared folder; it needs `sh`, `cp` and `mv`. `quota_gib` (default 200) is each researcher's storage and `max_model_gib` (default 60) the largest model, until an admin changes them on **Administration, Features**; `share_gib` is the GPU memory of a booked share, used to warn when a model will not fit. `hub_url` is for tests only. Each `[[models.publish]]` names where an approved model of one tier is copied: `node` and `claim` are the server and claim that hold that tier's models folder, and `serving_root` is where the engine sees it (default `/data/models`). Optional `gpu_gib` is the GPU memory one engine of that tier has; with it, the model page and the requests list warn when a model will not fit there. Without a target for a tier, requests for it are refused with a plain message.

**`[extensions]`**: absent means no extension can be installed and no extension routes exist. `secret_file` and `signing_keys` as in section 4.1; `schedule_utc_offset_minutes` is the offset used for extension schedules (330 for India).

## 8. Cut-over from the development host to production

Moving to production changes configuration, not code ([ARCHITECTURE.md](ARCHITECTURE.md) section 11). The data moves with `studio-backup`. The order below keeps the development host untouched until the last step, so the way back stays open.

The sequence below uses only commands that exist in the repository, but it has not been run end to end. Rehearse it once on the production host with a scratch database name first.

### 8.1 Before the day

1. IT provides the host: Linux with systemd, a deploy user with lingering enabled, `curl`, `tar`, `openssl`, a directory with PostgreSQL 16 programs (`postgres`, `initdb`, `psql`, `pg_isready`), nginx with a valid certificate for the production name, and Docker only if grading runs here.
2. IT opens the outbound connections in section 3.2 from the host: `aistudio.reva.edu.in:443`, Entra, the SMTP relay and Teams if used, and `www.kaggle.com` and `storage.googleapis.com` if Kaggle is on. Test each with `curl -sS -m 10 -o /dev/null -w '%{http_code}\n' <address>`.
3. IT registers the Entra application with redirect `https://studio.example.org/api/auth/oidc/callback`. No groups claim and no groups are needed. Keep both the development and production redirect addresses registered until the cut-over is over.
4. MiPhi/IT creates the scoped Rancher user and keys (4.3), and a router key.
5. Lower the production DNS record's TTL a day ahead.
6. Pick the release: the one running on the development host (`readlink $base/current` there), unless a newer one has been through its smoke test.
7. Write the production `studio.toml` (section 7) and put each secret in its own file under the secrets directory, mode 0600. Keep a sealed copy of every secret that cannot be re-issued (4.1).

### 8.2 Install the production host with an empty database

1. Copy `reva-studio-<version>.tar.gz` (from the GitHub release, or `deploy/rivo/build-release.sh <version>`) and unpack it to a temporary folder as in [deploy/rivo/README.md](../deploy/rivo/README.md) "Fresh host".
2. Create the database password and run the database setup alone, so the database exists and is empty:

   ```bash
   install -d -m 0700 ~/reva-studio/config
   (umask 0177; openssl rand -hex 24 > ~/reva-studio/config/db_password)
   PG_BIN=/path/to/pg/bin ~/reva-studio-upload/reva-studio-<version>/deploy/postgres-setup.sh
   ```

3. Check the config with the release's own binary (this never touches the database):

   ```bash
   ~/reva-studio-upload/reva-studio-<version>/bin/studio-server --check-config ~/reva-studio/config/studio.toml
   ```

   It must print `config OK`. Fix what it names and repeat.

### 8.3 The cut-over window

Tell people when. The window is as long as one backup, copy and restore: plan for under an hour, and nothing entered on the development host during it survives.

1. On the development host, stop writes and take the final backup:

   ```bash
   systemctl --user stop studio-server.service
   systemctl --user start studio-backup.service
   ls -lh ~/reva-studio/backups
   ```

   Leave `studio-pg.service` running. Copy the newest archive to the production host.
2. On the production host, restore into the empty database and an empty file store directory (the `[blobs] root`), as in [RUNBOOK.md](RUNBOOK.md) section 4.1, using the unpacked release's `bin/studio-backup` and the production `database_url`. The command prints one line on success and a plain message on any mismatch; do not go on after a mismatch.
3. Install and start. `database_url` exists, so `install.sh` skips database setup and starts the server on the restored data:

   ```bash
   ~/reva-studio-upload/reva-studio-<version>/deploy/install.sh reva-studio-<version>.tar.gz
   ```

   It waits up to 60 seconds for `/readyz` and puts nothing back when it is the first release. If it fails, read the log lines it prints; do not delete the restored database.
4. Install the nginx site for the production name (reference: `deploy/rivo/nginx/reva-studio.conf`; fill the certificate paths; the file names `rivo.race.reva.edu.in` and must be changed to the production name), test with `nginx -t`, reload.
5. Smoke test, first on loopback, then on the public name. Production signs in through Entra, so skip the optional account file:

   ```bash
   bash ~/reva-studio-upload/reva-studio-<version>/deploy/smoke-test.sh
   bash ~/reva-studio-upload/reva-studio-<version>/deploy/smoke-test.sh https://studio.example.org
   ```

6. Point DNS at the production host.
7. Sign in as the first admin (section 4.5), set a faculty member's role on People, then sign in as that faculty member and as a student. Check: the three navigations differ; Chat answers; the admin monitoring page shows GPUs; the cluster console shows nodes; an enrolled student sees their labs. Watch `journalctl --user -u studio-server.service -f` for `"level":"ERROR"`.
8. Install the backup timer (RUNBOOK 3.1), run `restore-rehearsal.sh` once, and set up the off-host copy.
9. Retire the development host's Rancher key (rotation 4.4 applies to production: the production host already has its own scoped keys).

Keep the development host stopped, not deleted, for at least two weeks.

## 9. Roll-back

### 9.1 A bad release (same host)

Section 6 of [RUNBOOK.md](RUNBOOK.md) is the authority. In short:

- `install.sh` restarts into the new release and waits 60 seconds for `/readyz`. If it does not become ready, it puts the previous release back by itself and exits with an error.
- `~/reva-studio/current/deploy/install.sh --rollback` points `current` back at `previous` and restarts. It switches only the program: it keeps the three newest releases plus `current` and `previous` and never touches the database. Running it again returns to the release you left.
- Take a backup first, every time (`systemctl --user start studio-backup.service`).
- Migrations only go forward when a release starts. If the new release added a migration, do not roll the program back by itself: the older program refuses or misbehaves on the changed database. Roll forward with a fixed release, or restore the backup taken before the upgrade into a new database, run the previous release against it, and accept that anything entered since is lost. To tell whether a release added a migration: compare `tar -xOf <pre-upgrade archive> manifest.json | grep migration_version` with the release notes.
- Config that fails: `install.sh` checks the new config with the new binary before it restarts anything; on failure nothing has changed. The previous `studio.toml` copy is yours to keep: copy it before every edit.

### 9.2 A failed cut-over to production

Before DNS is switched, the development host is only stopped: start it (`systemctl --user start studio-server.service`) and tell people it is back. Nothing was changed on it.

After DNS is switched:

1. Stop the production server (`systemctl --user stop studio-server.service`), keep its data.
2. Start the development host's server, point DNS back (the lowered TTL makes this quick).
3. Anything entered on production since the switch is not on the development host. If that matters, take a production backup first (`systemctl --user start studio-backup.service`) and restore it into the development host the same way as in 8.3, instead of starting the old data.
4. Keep both Entra redirect addresses registered until the way back is closed.

### 9.3 Stage 2 notebooks

[NOTEBOOKS_IN_CLUSTER.md](NOTEBOOKS_IN_CLUSTER.md) section 6 describes switching back from the cluster hub to the pilot hub. Work students did on the cluster is not in the pilot volumes.

## 10. If it breaks

Run these first, as the deploy user (add `export XDG_RUNTIME_DIR=/run/user/$(id -u)` if they say "Failed to connect to bus"):

```bash
systemctl --user status studio-server.service studio-pg.service --no-pager
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8787/readyz
journalctl --user -u studio-server.service -n 50 --no-pager
```

`/healthz` 200 means the process runs. `/readyz` 200 means it can reach its database; 503 means it cannot. Nothing in this table loses data by itself: bookings and queued grading wait in the database.

| What people see | Likely cause | First step | If that does not help |
|---|---|---|---|
| Nothing loads, browser error | nginx or TLS certificate (expired, wrong name) | `curl -I https://<site>` and `sudo nginx -t` | Certificate renewal: IT. Studio is not the cause if `/readyz` on loopback is 200 |
| Pages load, nothing saves, sign-in fails, `/readyz` 503 | PostgreSQL down or disk full | `systemctl --user restart studio-pg.service`, then `studio-server.service`; `df -h ~` | RUNBOOK 2.4 and 2.5. Never delete files in the data directory |
| "Your REVA AI Studio account is disabled" | An admin disabled the person on People | Enable them on People; they sign in again | `users.disabled_at` |
| "Sign-in refused ... contact" | Only with a group map: the person is in no mapped Entra group | Add them to the right group, or remove the group map so the studio decides | Group map in `[identity.groups]` |
| Nobody can sign in, Entra page errors | Client secret expired, wrong redirect address, Entra outage | Log lines with `identity`; check secret expiry and that `<public_url>/api/auth/oidc/callback` is registered | Sign in as the emergency administrator (sign-in page, **Administrator password sign-in**), fix the setting in **Administration, Sign-in**, test and turn on. If the setting is in `studio.toml` instead and there is no emergency administrator: set `[identity] adapter = "local"` with one admin account whose password is in a 0600 file, restart; revert after |
| Chat and gateway say the model service is unavailable | Router down, or the router key expired (401 or 403) | RUNBOOK 2.1: `curl` the router's model list | Router down: MiPhi. Key: rotate as 4.4 |
| Monitoring figures missing or old | Prometheus down, or the metrics key expired | RUNBOOK 2.2 | Rotate the key; Prometheus: MiPhi |
| "Open notebook" unavailable (pilot hub) | Hub or Docker stopped, or a full disk | RUNBOOK 2.3: `sudo systemctl restart reva-jupyterhub` | Journal of the hub; Docker running? |
| "Download lab" or "Submit your work" fails | File store missing or unmounted | RUNBOOK 2.6 | Do not restore over a mounted disk |
| A model upload fails at the first part with 413 | nginx is missing the `/api/clusterops/models/uploads/` location | Browser network tab shows 413 | Copy that location from `deploy/rivo/nginx/reva-studio.conf` and reload nginx |
| Cluster console shows errors or plans only | Key expired or scoped too narrowly; `dry_run_only = true` | Look at the status and the message on the page | Rotate or widen the key, deliberately (4.3) |
| A cluster change was applied that should not have been | Console with `dry_run_only = false` | The console's action history shows who and why | Undo it in Rancher; set `dry_run_only = true`; restart |
| No e-mail or Teams messages | SMTP relay or webhook rejects, or `[notifications]` missing | Log lines with `notifier` or the delivery rows with state `failed` | New relay password or webhook, restart |
| Backup missing or failed | `pg_dump` not on the path, disk full | `journalctl --user -u studio-backup.service -n 5`, `ls -lh ~/reva-studio/backups` | RUNBOOK 3 |
| A release made things worse | New release | Section 9.1 | Restore from the pre-upgrade backup if migrations ran |
| A secret was exposed | Copy of a secret file or a pasted key | Rotate the matching row in 4.1 now; Rancher keys by 4.4 | Check the audit table for what the key did |

Safe at any time: `systemctl --user restart studio-server.service` (people stay signed in; running grading and bookings continue afterwards). Never: delete anything under `$base/pgdata` or the file store, delete a Rancher volume or model folder by hand, or turn `dry_run_only` off to "see what happens".

Contacts (fill in, as RUNBOOK section 12): model router, Prometheus, Rancher, GPU cluster: MiPhi. Host, disk, network, nginx and certificates, Entra, mail relay: REVA IT. Application and releases: the platform team. Add names, numbers and the out-of-hours route here: **[verify]**.

## 11. What is not known, and who must answer

IT:

1. Who may reach the production site: campus network only, or the internet?
2. Which Rancher user created the key now in use, what rights does it have, and is it the only copy? (4.3)
3. Is the Rancher key one file or four? (4.3)
4. Will Docker be available to the service user on the production host? If not, grading cannot run there.
5. Is the JupyterHub pilot installed on the development host at all, and is Docker there?
6. Which host name and certificate for notebook servers (stage 2), and the address of Studio as the cluster sees it?
7. nginx and journald log retention on the host, and whether client addresses in nginx logs are covered by the privacy notice.
8. Off-host copy of the backups: where, how often, who.
9. Date and result of the last restore rehearsal; whether a monthly timer is wanted.
10. Entra: tenant and client secret lifetime. Group object ids only if the university wants Entra groups, not the studio, to decide roles.
11. SMTP relay host, port, security and whether it needs authentication; Teams webhooks.
12. Contacts and the out-of-hours route for section 10.
13. Which paths on the host layout for production: the no-root user layout (`$HOME/reva-studio`) or a root layout (`/etc/reva-studio`, `/var/lib/reva-studio`)?
14. Is anything scraping the metrics port 9464, and should it be?
15. OneDrive import: the three Entra changes in 4.6 (`Files.Read` delegated, the callback redirect URI, admin consent), and whether the host may reach `graph.microsoft.com` and `<tenant>-my.sharepoint.com`. Kaggle: whether the host may reach `www.kaggle.com` and `storage.googleapis.com`, and whether the college accepts that a person's notebook and chosen data go to their own Kaggle account when they run on Kaggle GPU (4.7).

MiPhi:

16. Does a cluster-scoped Rancher key work for Studio's reads and writes (section 4.3), and can the global `/v3` calls be given to a separate key?
17. Can the Rancher user for Studio list pods in `reva-inference`, so the GPU check counts the model servers (OPEN_QUESTIONS WP-10)?
18. Studio now calls `/researcher/v1` with its own router user (section 4.3). Has that user been given Inference Researcher on the Inference project?
19. Do router, engine and cache logs store prompt text, and for how long?
20. How `worker-1` keeps its MIG instances after a reboot, so `worker-2` GPU 0 can do the same (RUNBOOK 9.8); the MIG instance ids behind `[monitoring] gpus`.
21. Is Kueue installed; which images may researchers run; where do checkpoints live?
22. Which registry holds the grader, session, trainer and helper images, and is a pull secret needed?
23. Answered: rivo no longer mounts `studio-datasets`. The studio copies each version to it with a Job in `reva-finetune` that downloads from `<public_url>` (RUNBOOK 9.10). The volume uses the `reva-datasets` class: two replicas, `Retain`, daily snapshots kept for seven days. Still open: does the helper image trust rivo's certificate, and should those snapshots also go to an off-cluster Longhorn backup target?
24. aiDAPTIV sessions from bookings (RUNBOOK 9.11): may Studio turn on `[booking.aidaptiv]`; should `${USER_ID}` in `finetune-pod-template` be the researcher's cluster user name; may Studio's key create pods and volume claims in `reva-finetune`; may aiDAPTIV sessions use the R1 to R3 slices that bookings use; and which Grafana address is the NVMe Offload dashboard. For aiDAPTIV fine-tuning runs (RUNBOOK 9.14): which image and tag to use, whether the `exp_config` keys Studio writes match MiPhi's template (compare with the admin preview), whether `data_path` may be a folder, and may Studio run the Job's pod privileged on `worker-1`.
25. Researchers' own models (RUNBOOK 9.12): can rivo reach pod addresses in `reva-finetune` on port 8000 (the studio calls a private engine there directly), and which local claim on `worker-2` holds the student models folder, so student-tier sharing can get a `[[models.publish]]` target?

The platform owner (the university):

25. Retention period for each data group in 5.1, and a leaver and erasure procedure (today deletion is by hand).
26. `[grants]` has only the fixed-allowance adapter on `main`: is that acceptable for go-live?
27. Section 5.1 lists every table up to migration 0040. Migrations 0026 to 0028, 0031 and 0034 add no tables: a queue admission time, the teaching-rights permissions and an admin contact setting, the removal of the prompt retention setting, the research-model permissions, and the emergency mark on a local account. A later migration must add its tables to 5.1.

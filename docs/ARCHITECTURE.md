# REVA AI Studio — Architecture

Status: proposed, for Director and IT review · 2 December 2026
Companion documents: [BUILD_PLAN.md](BUILD_PLAN.md) · diagrams in [diagrams/](diagrams/)

Items marked **[verify]** are not confirmed against the live cluster or with REVA IT / MiPhi. They are collected in section 15.

## 1. What is being built

REVA AI Studio is one web platform for four kinds of people:

| Person | What they do in REVA AI Studio |
|---|---|
| Student | Open an assigned lab, run it in a notebook, call the shared teaching model, submit, see the score. Fine-tune a small model in the class GPU pool without booking. |
| Faculty | Build a lab, declare what compute it needs, publish it to a cohort and a class slot, watch a live class, review and release grades. |
| Researcher | Book a 48 GB slice for an interactive session, queue batch and fine-tuning jobs, run a shared endpoint. |
| Admin | See all four GPUs, set the allocation policy, approve requests, manage models, people and quotas, read the audit log. |

It runs on `https://rivo.race.reva.edu.in` for development and testing. It reaches the GPUs only through `https://aistudio.reva.edu.in`. After IT approval it moves to a production host by changing configuration, not code (section 11).

### Goals

1. A class of 60 students completes a lab inside a timetabled slot with p95 response under 30 s and at least 95 % of requests succeeding.
2. Every GPU-hour is either serving, booked, queued work, or lent to the other pool. Target utilisation is set per unit in the GPU design document.
3. No student or researcher holds a cluster credential. All cluster access is made by the REVA AI Studio server and is audited.
4. A feature can be added, removed or replaced without touching other features (section 4).
5. The code reads as the work of one careful team: one way to do each thing, small modules, tests that describe behaviour.

### Non-goals for the first release

Multi-campus tenancy, billing, a marketplace of third-party plugins loaded at run time, replacing Rancher or the vLLM stack, and mobile apps.

## 2. System context

![System context](diagrams/01-system-context.svg)

The browser talks only to REVA AI Studio. REVA AI Studio talks to four things on the cluster side, all under `https://aistudio.reva.edu.in`:

| Cluster service | Path | Used for | State today |
|---|---|---|---|
| Rancher Kubernetes proxy | `/k8s/clusters/local` | Create and delete pods and jobs, read nodes, quotas and events | Exists. `/v3` answers 401 without a token, as expected. |
| Inference routers | `/student/v1`, `/researcher/v1` | OpenAI-compatible chat, completions, embeddings | Exists. `/student/docs` answers 200. |
| Prometheus | Rancher service proxy into `cattle-monitoring-system` | GPU memory, utilisation, temperature, power; vLLM latency | Verified 2 Dec 2026: `/k8s/clusters/local/api/v1/namespaces/cattle-monitoring-system/services/http:rancher-monitoring-prometheus:9090/proxy`. DCGM and LMCache metrics present; vLLM metrics are not scraped. |
| JupyterHub | `/jupyter` | One CPU notebook server per student | Not installed. Stage 1 runs the hub on rivo instead (section 6.3); stage 2 moves it here and needs MiPhi agreement. |

## 3. Deployment

![Deployment](diagrams/02-deployment.svg)

### 3.1 Development and test host

`rivo.race.reva.edu.in` already serves HTTPS through nginx 1.24 on Ubuntu with a valid certificate, and redirects HTTP to HTTPS. HTTPS is required: secure cookies, the OIDC redirect, and browser microphone access for the tutor all depend on it.

| Component | How it runs | Notes |
|---|---|---|
| nginx | Existing | One `location /` block to `127.0.0.1:8787`. `proxy_buffering off` and a 300 s read timeout for token streams. WebSocket upgrade headers for notebooks. **[verify]** whether `/` on this host is free or REVA AI Studio must use its own server name. |
| `studio-server` | systemd unit, one binary | Serves the built React app, the API, the inference gateway, the notebook proxy, and the background workers. |
| PostgreSQL 16 | Local service | State, audit log and job queue. Nightly `studio-backup` dump. |
| File store | Local directory | Lab bundles, submissions, executed notebooks. Behind the `BlobStore` trait so it can become S3-compatible storage later. |
| Secrets | Files, mode 0600, owned by the service user; or sealed in Postgres when an administrator saves them from the admin screens | Rancher service token, router keys, OIDC client secret, JWT signing key. The sealed store sits behind the `SecretSource` port in `studio-auth` (section 8.1). |
| JupyterHub (stage 1) | systemd unit, DockerSpawner | Hub on `127.0.0.1`, reached only through `studio-server` at `/jupyter`. One container per student on a Docker network of its own (section 6.3). |

There is no Redis, no message broker and no separate worker deployment. The job queue is a Postgres table read with `FOR UPDATE SKIP LOCKED`; that is enough for the booking clock and grading jobs at this scale and removes a moving part.

### 3.2 Network rule

REVA AI Studio makes outbound HTTPS on 443 to `aistudio.reva.edu.in` and to the identity provider. The only connection inward from the cluster is a dataset copy Job fetching one dataset version from `/api/datasets/sync/files` with a one-time token (RUNBOOK 9.10). REVA AI Studio never uses SSH (port 32222) and never uses a personal Rancher login.

### 3.3 Cluster-side changes REVA AI Studio needs

These are requests to MiPhi / IT, not things REVA AI Studio does by itself:

1. A Rancher **service account** for REVA AI Studio with a role limited to the namespaces `reva-inference`, `reva-finetune`, `reva-notebooks` and read access to nodes and metrics.
2. One long-lived router key for REVA AI Studio, separate from any person's key, whose Rancher user passes `inference-auth`'s access review on both `student-router` and `researcher-router` (Inference Student and Inference Researcher on the Inference project). People never need a Rancher key of their own to call a model.
3. For stage 2 only: JupyterHub installed in a new namespace `reva-notebooks`, CPU-only, exposed at `/jupyter`. The stage 1 pilot runs on rivo and needs nothing from the cluster.
4. Student GPU 0 on `worker-2` reconfigured as 4 × 24 GB MIG (`nvidia.com/mig-1g.24gb`) for class fine-tuning (RUNBOOK 9.8).
5. Kueue installed for the queued and lent workloads.

## 4. Plugin architecture

![Plugin architecture](diagrams/03-plugin-architecture.svg)

Three different things are called "plugin" in practice. The design separates them.

**Core feature plugins** are the platform's own capabilities: labs, booking, the gateway. Each is a Rust crate plus a folder of React pages, compiled into the host and listed in one registry file (sections 4.1 to 4.6).

**Extension plugins** are written by other developers in any language and run as separate services that talk to the host over a versioned HTTP protocol (section 4.7). There is no loading of foreign code into the host process: shared libraries tie plugins to one language and compiler, and WebAssembly components still lack mature tooling for Python and Node **[verify before revisiting]**.

**Adapters** connect a port (a trait) to a real system: JupyterHub, the vLLM router, Rancher. The adapter is chosen in `studio.toml`. This is what makes the move from rivo to production, or from the real cluster to a laptop, a configuration change.

### 4.1 The contract a core feature plugin implements

Crate `studio-plugin`:

```rust
pub trait Plugin: Send + Sync + 'static {
    fn id(&self) -> &'static str;
    fn permissions(&self) -> &'static [Permission];
    fn routes(&self) -> Router<PluginState>;
    fn nav(&self) -> &'static [NavEntry];
    fn jobs(&self) -> Vec<JobHandler>;
    fn subscriptions(&self) -> Vec<Subscription>;
}

pub struct PluginState {
    pub db: Db,
    pub ports: Arc<Ports>,
    pub bus: EventBus,
    pub jobs: JobQueue,
    pub clock: Arc<dyn Clock>,
}

pub struct Ports {
    pub identity: Arc<dyn IdentityProvider>,
    pub inference: Arc<dyn InferenceBackend>,
    pub notebooks: Arc<dyn NotebookRuntime>,
    pub compute: Arc<dyn ComputeProvider>,
    pub metrics: Arc<dyn MetricsSource>,
    pub blobs: Arc<dyn BlobStore>,
    pub notifier: Arc<dyn Notifier>,
}
```

The host calls every method once at start-up. It mounts `routes()` under `/api/<id>`, inside the audited router, so no plugin can add an unaudited write. It registers `permissions()`, serves the merged `nav()` at `/api/shell/nav` filtered by the caller's permissions, starts `jobs()` on the job runner, and wires `subscriptions()` to the event bus.

### 4.2 Rules that keep plugins independent

| Rule | How it is enforced |
|---|---|
| A plugin crate never depends on another plugin crate. | A test reads `cargo metadata` and fails when a crate under `crates/plugins/` depends on another one. |
| A plugin that needs another plugin's behaviour asks for a trait in `studio-ports`, which the host wires up. | Chat calls the model through `ChatMeter`, which the gateway implements, so every chat answer is metered and budgeted like the gateway's own requests. |
| Plugins talk to each other through events and through ids, not function calls. | Event types live in `studio-plugin::events`. |
| A plugin owns its tables. Table names carry the plugin prefix. Only that plugin's `store` module holds SQL for them. | A test greps SQL strings for foreign prefixes. |
| A plugin never calls `reqwest` directly. External calls go through a port. | `reqwest` is not in any plugin's `Cargo.toml`. |
| A plugin never reads the wall clock directly. | `Clock` port; Clippy `disallowed-methods` for `Utc::now`. |
| Every route declares the permission it needs. | The `authorize` extractor takes a `Permission` constant; a test lists routes without one. |

Migrations stay in the single ordered set in `crates/studio-db/migrations`, each with its `.down.sql`, because backup and restore depend on one migration history. Ownership is by table prefix, not by separate migration tables.

### 4.3 Feature plugins in the first release

| Plugin crate | Owns | Publishes events | Reacts to |
|---|---|---|---|
| `studio-people` | cohorts, enrolments, access requests, compute grants | `NotificationRequested` (a GPU-time request was decided) | — |
| `studio-labs` | labs, versions, assignments, class slots | `LabPublished` | — |
| `studio-grading` | submissions, grading runs, scores | `NotebookSubmitted`, `GradesReleased` | `LabPublished` (set up grading for the lab) |
| `studio-gateway` | usage rows, caps, priority classes | — | `NotebookStopped` (revoke the lab's tokens) |
| `studio-notebooks` | notebook sessions, notebook versions | `NotebookStopped` | `NotebookSubmitted` (keep a version) |
| `studio-booking` | slices, bookings, standby queue, queued jobs, lending | — | — |
| `studio-finetune` | fine-tune job specs, run records, class datasets, lab windows and the class queue | — | — |
| `studio-monitoring` | alert acknowledgements | — | — |
| `studio-datasets` | datasets and their versions, notebook choices, hide and show audit, storage limits and requests, OneDrive connections and copies, cluster and aiDAPTIV copy state, aiDAPTIV marks | — | — |
| `studio-kaggle` | Kaggle connections, Kaggle dataset imports, Kaggle GPU runs and their pulled output | — | — |
| `studio-notifications` | preferences, deliveries, templates, due-soon reminders | — | `NotificationRequested` (send it), `LabPublished` and `GradesReleased` (tell the class) |

The events are the ones in `studio_plugin::events`; booking, fine-tuning, monitoring and datasets neither publish nor subscribe. The extension host also forwards `LabPublished` and `GradesReleased` to extensions that subscribe to `labs.published` and `grading.released`.

### 4.4 Ports and adapters

| Port (trait) | Crate | Production adapter | Local / test adapter |
|---|---|---|---|
| `IdentityProvider` | `studio-ports` | OIDC with PKCE, discovery and id-token verification | Local users with argon2 |
| `InferenceBackend` | `studio-ports` | vLLM router over HTTPS | Scripted fake that streams fixed tokens |
| `NotebookRuntime` | `studio-ports` | JupyterHub REST API, the same adapter for the hub on rivo and in the cluster | In-memory fake |
| `ComputeProvider` | `studio-compute` | `KubernetesProvider` pointed at the Rancher proxy | kind cluster (`deploy/kind`) |
| `MetricsSource` | `studio-ports` | PromQL over the Rancher service proxy | Recorded fixtures |
| `BlobStore` | `studio-ports` | Local directory | Temp directory |
| `Notifier` | `studio-ports` | SMTP, Teams incoming webhook | Collects messages in memory |

`studio-cluster` holds the three adapters that speak to `aistudio.reva.edu.in`. They share one HTTP client, one base URL and one retry and timeout policy.

### 4.5 Front-end plugins

Each plugin has a folder `web/src/plugins/<id>/` that exports one manifest:

```ts
export interface StudioPlugin {
  id: string;
  routes: RouteObject[];
  nav: NavItem[];
}
```

Pages are loaded with `React.lazy`, so a student's browser never downloads the admin screens. `web/src/plugins/index.ts` is the only file that lists plugins. Navigation shown to a person is the server's `/api/shell/nav` answer, so hiding a link is never the only protection. The stack: React 18, TypeScript, Vite, React Router 7, TanStack Query, Zustand, Tailwind, Vitest.

### 4.6 Adding a plugin later

Create `crates/plugins/studio-<id>`, implement `Plugin`, add one line to the registry in `studio-server`, add `web/src/plugins/<id>/`, add one line to the web registry, add migrations with the new prefix. Nothing else changes.

### 4.7 Extension plugins in any language

Developers outside the core team extend REVA AI Studio with plugins written in Python, TypeScript on Node, Rust, Go, or any language that speaks HTTP. An extension is a separate service; the host never loads its code. This is the pattern used by JupyterHub services, GitHub and Slack apps, and Kubernetes admission webhooks: a manifest, signed requests, scoped tokens and signed webhooks. It works in every language because it needs nothing beyond HTTP and JSON.

| Concern | How it works |
|---|---|
| Registration | The extension publishes a manifest (`plugin.json`): id, version, protocol version, base URL, the routes it serves, the permissions it defines and the host permissions it needs, nav entries, subscribed events, and its UI module. An admin installs it from the admin console. The host validates the manifest against a JSON Schema. Nothing is active until an admin approves the requested permissions. |
| Routes | The host proxies `/api/ext/<id>/...` to the extension after sign-in, the permission check and the audit record. The extension never sees the user's cookies. |
| Identity | Each proxied request carries a token signed by the host (Ed25519 JWT, 60 s life): user id, persona, granted permissions, request id. The host publishes its key set at `/.well-known/jwks.json`. |
| Calling the host | The extension calls the public REST API, the same OpenAPI document the web app uses, with an installation token limited to the permissions the admin approved. It has no database access. |
| Data | The extension keeps its own data, or uses a per-installation key-value store exposed by the host API. |
| Events | Subscribed events arrive as webhooks signed with HMAC-SHA256 over the timestamp and body, sent from an outbox table at least once, with retries, backoff and an event id for de-duplication. |
| Scheduled work | The extension asks the host for a callback on a cron expression or a delay; the host calls a route the manifest declares. |
| UI | A trusted extension ships a web component (an ES module) that the shell loads under its nav entry and hands an API client. An untrusted one runs in a sandboxed iframe. Both use the design tokens. |
| Versioning | The protocol is versioned (`v1`). The host supports the current and the previous major version. |
| Health | The host polls each extension's `/healthz`, answers its routes with a clear "unavailable" while it is down, and shows status in the admin console. |
| Hosting | On rivo as a container or systemd unit; in the cluster as a Deployment in a namespace for extensions. The host only needs its URL. |
| SDKs | Thin SDKs for Python, TypeScript and Rust: verify the request token and webhook signature, a typed API client generated from OpenAPI, and a local runner with a fake host. Other languages use the protocol directly. |
| Safety | No cluster credentials, no direct GPU access: an extension reaches GPUs only through host APIs (gateway, booking) under its approved permissions, with a rate limit per installation. |

Core features stay in Rust inside the host. The gateway, booking and grading need shared transactions, and the gateway's budget of under 20 ms before the first token leaves no room for an extra network hop. The web app uses the same public API as extensions, so anything the core screens can do, an extension can do through the API.

## 5. Crate map

A new Cargo workspace. Core crates sit in `crates/`, core feature plugins in `crates/plugins/`, extension SDKs in `sdk/`.

| Crate | Role |
|---|---|
| `studio-server` | Host binary: configuration, router, audit layer, plugin registry, extension proxy, static files |
| `studio-auth` | Sessions, OIDC with PKCE, local accounts (argon2), personas and permissions, `SecretString` and file secrets |
| `studio-db` | Connection pool, the single migration set, `TestDb`, the Postgres job queue and event outbox |
| `studio-plugin` | `Plugin`, `PluginState`, `Permission`, `NavEntry`, events, job and clock abstractions |
| `studio-ports` | Traits and value types for external systems; fakes behind the `fakes` feature |
| `studio-compute` | `ComputeProvider` and its Kubernetes implementation |
| `studio-cluster` | Rancher, vLLM router and Prometheus adapters for `aistudio.reva.edu.in`; JupyterHub client for the hub wherever it runs |
| `studio-observability` | Prometheus metrics for REVA AI Studio itself |
| `studio-backup` | Backup and restore |
| `studio-*` in `crates/plugins/` (8 crates) | Core feature plugins |

Inside every plugin crate the layout is the same, so a reader who has seen one has seen all:

```text
studio-booking/
  src/lib.rs        Plugin impl and nothing else
  src/domain.rs     types and pure rules (state machine, slot arithmetic)
  src/store.rs      SQL, one function per query
  src/service.rs    use cases: one transaction each
  src/http.rs       handlers, request and response types
  src/jobs.rs       background handlers
  tests/            behaviour tests against TestDb and fakes
```

## 6. How the platform works

### 6.1 GPU layout

![GPU layout](diagrams/04-gpu-layout.svg)

The rules for who gets which unit, the weekly supply arithmetic and the lab-to-rung mapping are in `REVA_GPU_Allocation_and_Studio_Design.md`. This document covers how the software enforces them.

`studio-booking` keeps a `gpu_slices` table as the source of intent. A reconcile job runs every minute, reads the nodes and pods through `ComputeProvider`, and reports any difference (a pod on a slice with no booking, a slice that the cluster does not advertise). It reports; it does not delete anything it did not create. Every pod REVA AI Studio creates carries the labels `studio.reva.edu.in/booking` and `studio.reva.edu.in/user`, which is how it recognises its own.

### 6.2 Shared inference

![Inference request](diagrams/05-inference-request.svg)

Lab code calls `https://rivo.race.reva.edu.in/api/gateway/v1/...`, which has the same shape as the OpenAI API. The token it uses is minted by REVA AI Studio for one person and one lab, lasts as long as the notebook session, and is worthless against the cluster. Anyone who may use the models (students, faculty, administrators, management, researchers and people with the Inference only role) can also make a personal access key on the Access keys screen (under My account for students and faculty, under AI models for administrators and researchers): a name, an expiry in days or on a chosen date within the limits set under Settings, Access key rules (90 days by default, 180 at most), a set number of active keys (five by default), the secret shown once. The same screen gives the setup for opencode and other tools that speak the OpenAI API, built from the studio's `public_url` and the models running now. The key works only under `/api/gateway/v1/`, runs with that person's own caps and queue priority, stops working when the person loses the right to use the model, and can be revoked on the same screen. It is the way to use the class model from code outside a notebook.

The router has two tiers, `/student/v1` and `/researcher/v1`, configured as `[inference]` and the optional `[inference.researcher]`. The gateway decides per call which tiers the caller reaches: everyone reaches the student tier, and a caller holding `gateway.use_research_models` (the built-in Researcher role) reaches the researcher tier as well, unless the call carries a lab token, which always stays on the student tier. The same rule holds for a signed-in session, an access key (whose permissions are read again on every call) and a lab token. `/api/gateway/v1/models` lists the models of the reachable tiers, chat models first (student tier first) and then embedding models, each marked with its `kind`, and a chat request goes to the first reachable tier that lists the model; a model on no reachable tier is refused with 404 and "choose one from the model list". `/api/gateway/v1/embeddings` takes a text or up to 256 texts of up to 8,192 tokens each; a caller who reaches the researcher tier is served by the researcher router when it lists the embedding model, everyone else and every lab token by the student router. Embeddings go through the same per-person limit and queue as chat and are metered by the input tokens the router counts. An administrator can turn any model off for the gateway on the Model catalogue page (`gateway_models_off`); it is then left out of the model list and refused with 403 `model_turned_off`, while the cluster keeps serving it. Caps, the fairness queue, usage rows and the audit stay per person, whatever the tier. Chat uses the same rule without lab tokens: `/api/chat/models` marks each model with its tier and lists the researcher tier only to holders of `gateway.use_research_models` (the Researcher and Admin roles), a model both tiers serve once on the student tier; a chat answer is metered on the tier of the chosen model, and a researcher-tier model is refused with 403 `research_model` to anyone else. Chat starts on the first student chat model.

Chat puts a system prompt first in every conversation; the browser cannot send one. Holders of `labs.create` or `gateway.use_research_models` (faculty, researchers, admins) get the `direct` prompt. Everyone else gets a tutor prompt (`tutor_relaxed`, `tutor_standard` or `tutor_strict`), at the strictest setting among the batches whose class list holds them (the `Roster` port), or standard. The prompt texts are rows of `chat_prompts`; the setting of each batch is in `chat_batch_tutoring` and is changed through `PUT /api/chat/tutoring/batches/{batch}` by holders of `people.import_roster` on that batch (its batch teachers and admins). Every prompt tells the model never to reveal lab solutions or hidden checks; Chat never puts them in the conversation.

A chat message can name attachments uploaded through `POST /api/chat/attachments` (the raw file as the body, its name in `?name=`). Chat detects the type from the bytes, refuses anything over 20 MB, encrypted PDFs and Office files whose zip entries are too deep, too large, too compressed or larger than they declare, keeps the file in the blob store under `chat/attachments/{user}/{id}` with a row in `chat_attachments`, and deletes files older than 24 hours on each upload, since the conversation itself lives only in the browser. When a message is sent, Chat reads each file again and adds its text (PDF pages, Word paragraphs, sheets as Markdown tables with a numeric summary, slides with notes) to the message, up to 48,000 characters in all. Images (pictures, scanned PDF pages, slide images) go as OpenAI `image_url` parts only to models listed in `vision_models` under `[inference]` or `[inference.researcher]`; `/api/chat/models` marks those with `vision: true`, and a text-only model gets a note that the images were left out. Macros are never read and external or out-of-package links in a deck are never followed. Uploads are audited like every other write.

The reading itself lives in the `studio-documents` crate, shared with the gateway. `POST /api/gateway/v1/chat/completions` accepts OpenAI `image_url` parts and `file` parts in user messages. An image must be a base64 `data:` URL of PNG, JPEG, WebP or GIF whose bytes match the declared type; links are refused so the server never fetches a URL a caller supplies. A file must be a `data:` URL of a PDF or Word (.docx) file; its text is read on the server (at most two files at a time, 20 seconds each) and sent as a text part headed with the file name, and a PDF with no text layer is refused. Word files with macros are refused. Audio and other part types are refused. The settings `gateway.max_images`, `gateway.max_image_mib` and `gateway.max_file_mib` bound them, the 16 MiB request body bounds the whole, and lab tokens may not send images or files, as with tools. Each image counts as 2,048 tokens in the estimate made before the request is sent; usage is recorded from the engine's `prompt_tokens`.

The gateway applies, in order: identity, the caps for that lab (512 tokens in, 128 out by default; 2,048 in for retrieval labs), a set number of requests in flight per person (later ones wait behind that person's own), then a priority queue (live class, graded work, tutor, playground) in which people waiting in the same class take turns. It clamps `max_tokens` before forwarding, streams the answer back without buffering, and writes one usage row. A request is refused only when the queue, or that person's share of it, is full, or when it has waited the longest wait allowed; the gateway then answers 429 with a `Retry-After` and the queue position, which the notebook helper shows to the student as "you are number 7".

Fifteen minutes before a reserved class slot, a job sends a warm-up request so the first student does not pay the load time.

### 6.3 Notebooks

A lab's manifest says where its notebook runs. There are two places, and the student does not choose between them.

| Where | How | Server memory per student | Used for |
|---|---|---|---|
| In the browser | JupyterLite: Python compiled to WebAssembly (Pyodide) runs on the student's own machine. REVA AI Studio serves the lab bundle and a small client that calls the gateway with the lab token. | None | Year 1 labs, CPU labs using numpy, pandas and scikit-learn, and labs that only call the shared model over HTTP |
| On a server | JupyterHub starts one notebook server per student in its own container, with a memory and CPU limit | 1 GB by default, set by the lab manifest | Labs needing PyTorch, Transformers, larger files or a terminal; researchers |

Browser notebooks cannot load PyTorch or Transformers, download 10 to 20 MB on first open, and run a few times slower than a server. Faculty choose the server for any lab where that matters.

**Server notebooks are delivered in two stages.**

| | Stage 1: pilot on rivo | Stage 2: in the cluster |
|---|---|---|
| Hub runs on | `rivo.race.reva.edu.in`, beside REVA AI Studio | The cluster, namespace `reva-notebooks` |
| Each student's server | A Docker container on rivo (DockerSpawner) | A pod on a GPU worker's CPUs (KubeSpawner) |
| Capacity | Set by rivo's memory: about 60 students at 1 GB plus REVA AI Studio and the hub **[verify rivo's size]** | About 1,000 GB of RAM across the two workers |
| Needs from others | Docker on rivo | MiPhi agreement to install the hub |
| Purpose | Development and the first class of 60 | Classes beyond a pilot, and the 2,000-a-day case in section 13 |

The hub cannot stay on rivo while servers run in the cluster: JupyterHub must reach each server directly, and pods are not reachable from rivo. Stage 2 therefore moves the hub, not only the servers. REVA AI Studio side does not change between stages: the `jupyterhub` adapter talks to the hub's REST API in both, and only `hub_url` in `studio.toml` changes.

REVA AI Studio is registered in JupyterHub as a service with an API token. When a student opens a server lab the notebooks plugin asks the hub to start that user's server with the lab bundle mounted, then proxies `/jupyter/user/<name>/...` to the hub with the user's hub token added on the server side. The browser stays on the rivo origin and never holds a hub credential. Servers stop after 30 minutes idle; the home folder is kept.

**Notebook versions.** Each student can keep up to 20 versions of their notebook per lab, with outputs, and open, compare or restore any of them. A version is a row in `notebooks_versions` (kind, optional note, size, a SHA-256 digest, time) and the `.ipynb` file in the blob store under `notebooks/versions/<student>/<lab>/<version>.ipynb`.

| How a version is made | When | Kind |
|---|---|---|
| The student presses Save version, with an optional note of up to 200 characters | Any time the notebook is open | `manual` |
| Grading publishes `NotebookSubmitted` after a submission commits; notebooks keeps the submitted file | Every submit | `submitted` |
| The student presses Stop notebook, or leaves a browser lab | End of a session | `session_ended` |
| Restore keeps the working notebook first | Every restore | `before_restore` |

- **Where the working notebook is read.** A browser lab's notebook lives in the browser (IndexedDB), so the page reads it through JupyterLite's contents service and sends it with Save version, Restore and Stop. A server lab's notebook lives in the student's home folder; the studio reads and writes `labs/<lab>/<file>.ipynb` through the Jupyter contents API with the student's hub token, server side.
- **Limits.** At most 20 versions per student and lab. Saving the 21st drops automatic versions oldest first, then the oldest saved by the student; the version just made is never dropped. The insert and the trim run in one transaction under an advisory lock on the student and lab. A notebook over 20 MB is refused with a plain message to clear large outputs. Automatic versions on stop and before a restore are skipped when the notebook has not changed since the newest version.
- **Restore** keeps the working notebook as a `before_restore` version, then writes the chosen version back: to the home folder for a server lab, or into JupyterLite for a browser lab, which then reopens.
- **Compare** is a cell-by-cell diff of source and text outputs (longest common subsequence, no extra dependency). Images and rich outputs show as a short sentence.
- **Teachers** hold `notebooks.view_student_versions` through the `batch_teacher` role, scoped to their batches. A teacher sees a student's versions only when the student is in a batch they teach and the lab is published to that batch; they can open versions read only and cannot restore. The link is next to each student in Grading.
- **Gaps.** A server stopped by the hub for idleness is not snapshotted, because the studio is not told; the next Stop, submit or Save version covers it. A browser lab closed abruptly sends its last copy (read every minute) only when it fits a beacon (about 60 KB).

**Isolation on rivo.** In stage 1 student code runs on the same machine as REVA AI Studio, its database and the cluster keys, so the container rules in section 9 are required before the first student signs in, not hardening for later.

### 6.4 Labs and grading

![Lab lifecycle](diagrams/06-lab-run-and-grade.svg)

A lab is a versioned bundle: the notebook, data files, a `checks.py`, and a manifest that states the compute rung and the caps. Publishing to a cohort with a class slot runs a capacity check and answers Ready, Reserved or Conflict; a conflict blocks publishing.

The score comes from a grading job that the server starts: a clean container (Docker on rivo in stage 1, a pod in the cluster in stage 2), the submitted notebook executed top to bottom with a time limit, then `checks.py`. The executed notebook and the check results are stored. Nothing the browser reports is trusted for a score, which closes the gap in the prototype where completion state lived in page JavaScript.

### 6.5 Booking

![Booking lifecycle](diagrams/07-booking-lifecycle.svg)

The state machine is a pure function in `domain.rs`: `fn next(state, event, now) -> Result<State, Rejected>`. Every transition runs in one transaction that also writes the audit row and the outgoing event. Double booking is impossible at the database level: `bookings` has an exclusion constraint on `(slice_id, tstzrange(starts_at, ends_at))` for live states.

A booking clock job runs every minute and applies the time rules: release at 15 minutes with no check-in, reclaim at 20 minutes of GPU idleness (read from `MetricsSource`), end at the slot boundary with a five-minute warning. A reclaim sends the pod a termination signal with a grace period long enough to write a checkpoint; jobs restart from the last checkpoint. There is no pause-to-disk.

Lending: when a pool has a free unit and the other pool has a queue, the booking plugin admits the queued job as a borrowed workload through Kueue. If the owner pool needs the unit, the borrower gets five minutes' notice and is stopped.

Bookings are for researchers. Students fine-tune in the class pool (6.8) and do not book.

### 6.6 Requests and grants

A student asks for extra compute with a reason. Faculty endorse, the admin approves a block of hours for a slice size with an expiry. The grant is the budget the booking plugin charges. The whole chain is visible to the student.

### 6.7 Monitoring

`studio-monitoring` reads Prometheus through `MetricsSource` and shows all four GPUs by node and index, the nine units mapped onto them, the gateway's own latency and queue depth, and firing alerts. It links to Grafana for depth; it does not rebuild Grafana.

### 6.8 Class fine-tuning

Students fine-tune small models on `worker-2` GPU 0, split into four 24 GB MIG instances. Each instance runs one long-lived runner pod (`finetune-class-gpu-<k>`) that keeps the base models cached and trains several runs side by side. A student run is a small job with no GPU: it hands the dataset and settings to a runner through the artefacts volume, waits, and returns the report (loss curve, sample answer) as its termination message.

Admission runs under one database lock, on every submit and stop and once a minute. It estimates each run's memory in MiB, with `P` the parameters in millions:

```
weights     = P × 717 / 1000   (QLoRA, 4-bit)   or   P × 2048 / 1000   (LoRA, 16-bit)
adapters    = P × rank / 87
activations = micro_batch × seq_len × (614 + P × 1229 / 1000) / 1024
total       = (1024 + weights + adapters + activations) × 6 / 5
```

A run whose estimate exceeds `budget_gib` (22 of the 24 GB) is refused with the reason. Waiting runs are ordered with runs from a batch that has an open lab window first, then by the time they joined; the first run goes to the instance with the least free memory that still fits it and has fewer than `runs_per_slice` runs, and if it fits nowhere, nothing behind it starts. Each run trains for at most `run_minutes` and `max_steps`, and the runner passes it a memory cap. A student has `daily_minutes` of training a day and one run at a time. A teacher opens a lab window for a batch they teach.

### 6.9 Datasets

`studio-datasets` owns the dataset library that notebooks, class fine-tuning and the researcher queue read. Other plugins reach it only through the `DatasetLibrary` port in `studio-ports`; the host builds one `Library` and hands it to each.

- **Kinds and who sees what.** Shared (REVA) datasets are added by faculty and admins (`datasets.publish`) for everyone or for chosen batches. Mine: private is seen by its owner only. Mine: shared is seen by everyone who signs in. A dataset marked as containing personal data must stay private, and a shared one needs a licence; both rules are checked in the service and again by table constraints. Faculty and admins can hide a shared dataset with a reason: only its owner then sees it, and each hide or show writes a `datasets_audit` row.
- **Files and versions.** Files go through the studio, never straight to storage: an upload is a staging folder under `[datasets] root`, each file is streamed to disk with its size counted against the person's space left and the per-file limit, and saving it renames the folder to `<dataset id>/v<n>`. A re-upload is version `n + 1`; earlier versions are kept and listed. The preview reads the first rows of a CSV or JSON Lines file, or shows the first images, from the version's folder. A Parquet file is listed with a note that its rows are not previewed yet.
- **Storage limits.** Each person's limit is `student_quota_gib`, or `researcher_quota_gib` for anyone holding `datasets.store_more`, plus extra storage an admin approves (`datasets.oversee`) from the Requests inbox. Use counts every version and every upload in progress.
- **Copies on the cluster.** The library folder is on rivo; rivo mounts nothing from the cluster. Each version is copied one way to `[datasets] claim` (ReadWriteMany, `reva-finetune`) as `<dataset id>/v<n>`. The newest version of Shared (REVA) datasets, and of shared datasets that someone with `datasets.store_more` marks for aiDAPTIV, also goes to `[datasets] aidaptiv_claim` as `studio/<slug>/v<n>`; private and hidden datasets never do, because every aiDAPTIV user sees that folder. The wanted state is a `datasets_syncs` row per target and path (copy or remove; pending, running, done or failed, with attempts and back-off). Every change to a dataset reconciles its rows in the same transaction and queues a `datasets.sync` job. The job starts a helper Job per due row. The Job downloads the version from `/api/datasets/sync/files` with a one-time token whose hash is on the row, checks the file count and bytes, and renames the folder into place. The aiDAPTIV copy is pinned to `aidaptiv_node`. The job then reads the Jobs' phases back into the rows.
- **Where workloads see them.** **Add to notebook** puts a dataset in the person's notebook list; the next notebook server mounts each version's folder read-only at `~/datasets/<slug>/` (a Docker bind on rivo). A queued job names datasets by slug and gets each one read-only at `/datasets/<slug>/`, a `subPath` mount of the claim, checked again when the job is admitted. A job whose dataset's newest version is not copied yet is refused at submit (`dataset_not_ready`) or, if already queued, waits at admission without blocking the jobs behind it. A class run can use the person's own one-file JSON Lines dataset within its size limit; the text is copied into the run's dataset. The slug and the `~/datasets/<slug>/` path never change once a dataset exists, so other packages may refer to them.
- **OneDrive.** A per-person authorisation-code flow with PKCE against the sign-in Entra application, scopes `Files.Read offline_access`. The state and verifier are kept for ten minutes and bound to the person who started. The refresh token is sealed in the secret store as `datasets.onedrive.<user id>`, rotated on each use, and deleted on disconnect or when Microsoft refuses it. Browsing reads `/me/drive/root/children` and item children from Microsoft Graph. A copy is a background job that walks the chosen folder (at most 2,000 files, ten levels), checks the size against the person's space first, streams each download into an upload, and saves it as a new private dataset or a new version of one of theirs. Graph's download address is followed without the bearer token.

### 6.10 Kaggle

`studio-kaggle` lets each person use their own Kaggle account. It does not depend on `studio-datasets` or `studio-notebooks`: it declares two small traits of its own, `DatasetShelf` (room left, open a staging folder, keep it as a private dataset, discard it) and `NotebookFolders` (read a lab's notebook, put a file in its folder), and the host adapts `studio_datasets::Intake` and `studio_notebooks::LabFolders` to them. When either plugin is off, the host passes a stand-in that answers with a plain "not set up" message.

- **Account.** The Kaggle username is a row in `kaggle_accounts`; the API key is sealed in `studio_secrets` as `kaggle.key.<user id>`, the same store as OneDrive refresh tokens. It is checked once against Kaggle when saved and never returned.
- **Import.** `POST /api/kaggle/imports` reads the dataset's size from Kaggle, refuses it with 413 if it does not fit the person's storage, and queues `kaggle.import_dataset`. The job streams `datasets/download` into a staging folder of the library (counting bytes against the space left), unpacks a zip with a streaming reader that refuses unsafe paths, encrypted entries, more than 20 000 files and files that lie about their size, and keeps it as a private dataset with origin `kaggle`. Its notebook choice is set if the person asked, so it appears at `~/datasets/<slug>/` like any other dataset.
- **GPU runs.** `POST /api/kaggle/runs` pushes the lab's notebook through `kernels/push` as a private notebook `<username>/reva-<lab title>` with `enable_gpu` and `enable_internet` as chosen, and the chosen imports as dataset sources. A first cell links `/kaggle/input/<name>` to `~/datasets/<slug>` so the same code runs in both places. Unfinished runs are checked with `kernels/status` when the page asks, at most every 15 seconds and five at a time. **Pull output** queues `kaggle.pull_output`, which fetches `kernels/output`, keeps the files in the blob store and writes them to `kaggle-output/version-<n>/` in the notebook's folder; for browser labs the page writes them itself.
- **Policy.** `kaggle.import` (flag) is a Features rule; when it is off, imports are refused. Who may run on a Kaggle GPU is decided by the `kaggle.gpu` permission on each role (migration 0085 carried the old `kaggle.gpu_runs` rule into the built-in roles).
- **Web.** The Kaggle panels are added to the Datasets and notebook pages through the shell's panel slots (`StudioPlugin.panels`), so no plugin folder imports another.

## 7. Data model

![Data model](diagrams/08-data-model.svg)

Conventions: `uuid` primary keys (v7, time-ordered), `timestamptz` everywhere, `created_at` and `updated_at` on every table, states as Postgres enums that mirror Rust enums, money-like quantities (GPU hours) as integer minutes. No soft deletes; history lives in the audit log.

## 8. Identity, roles and permissions

Sign-in uses OpenID Connect with PKCE, implemented in `studio-auth`. The identity provider is Microsoft Entra ID: Rancher on `aistudio.reva.edu.in` already signs in against REVA's Entra tenant (verified 2 Dec 2026), so REVA AI Studio registers a second application in the same tenant. Until IT registers the application, the development host uses local accounts.

Each user has one `Persona` (`Student`, `Faculty`, `Researcher`, `Admin`), carried in the session claims. Access is checked by named permission, never by comparing personas:

| Persona | Example permissions |
|---|---|
| Student | `labs.open`, `grading.submit`, `gateway.use`, `finetune.run`, `people.request_compute` |
| Faculty | `labs.author`, `labs.publish`, `grading.review`, `people.endorse_request`, `finetune.open_lab_window`, `notebooks.view_student_versions` (batch teachers, scoped to their batches) |
| Researcher | `booking.book_researcher_slice`, `booking.queue_job`, `chat.use`, `finetune.run`, `gateway.use`, `gateway.use_research_models` |
| Admin | `booking.manage`, `people.approve_request`, `monitoring.view`, `gateway.configure`, `gateway.use_research_models` |

The studio decides roles; Entra only proves identity. Single sign-on accepts only a Microsoft-confirmed email address in an accepted domain (`reva.edu.in` and `race.reva.edu.in` unless changed on Administration, Sign-in; an empty list accepts every address) and refuses anyone else before an account is created. A person in no mapped group who holds no global role of their own gets the default role, Inference only (AI chat and the account pages) unless changed on the same page. An admin changes roles on Administration, People, and can add a person by REVA email with a role before their first sign-in; the first Entra sign-in with that email is matched to the added person. Roles set in the studio are kept at every later sign-in. Groups are mapped to global roles on Administration, Sign-in (table `sign_in_groups`); while that table is empty, the optional `[identity.groups]` in `studio.toml` is used instead. A mapped group gives its role at sign-in and takes it back when the person leaves the group; a role given by hand stays; a token with too many groups to list is refused while any group is mapped. When no group is mapped anywhere, roles that came from groups become studio roles, at once when the last mapping is removed on the screen and otherwise at the next start, so nobody loses access. Cohort membership, not the persona alone, decides which labs and which students a faculty member can see.

People (Administration, People) is the one place an admin manages a person: role, classes, last sign-in, whether they hold an access key, cluster access, and Disable. Disable sets `users.disabled_at`: the person's sessions are ended, the session and access-key lookups refuse them, and their keys work again when they are enabled. Cluster access is off for everyone until an admin switches it on for a person; the switch runs the cluster console's own Add a person, Turn back on or Deactivate change (recorded in its history), naming the Rancher user after the email before the `@` and binding the project roles that match the studio role. The role permissions behind each role are an advanced page (Settings, Advanced), read-only until an admin allows changes.

### 8.1 Settings and the secret store

`studio.toml` keeps what the server needs before it can reach its own database: `[server]`, `[database]`, `[blobs]`, `[secret_store]` (where the key file is) and `[emergency_admin]`. Sign-in and the five connections (cluster, class model router, researcher model router, Prometheus, Alertmanager) can be set by an administrator in **Administration, Sign-in** and **Administration, Connections**. Every other section still loads from the file. For a setting that exists in both places, the value saved in the studio wins; each screen says which one is in use.

- **Where values live.** Plain values in `studio_settings` (one JSON row per setting, with who saved it and when). Secrets in `studio_secrets`, sealed with AES-256-GCM from `ring`: a random 96-bit nonce per write and the secret's name as additional data, so a sealed value cannot be moved to another name. The 32-byte key is one file on the host (`[secret_store] key_file`, mode 0600), created on first start. At start the server opens every sealed secret; a different key stops it with a plain message, and a missing key while secrets exist is never silently replaced. `SecretString` has no `Serialize` and a redacted `Debug`, so a secret cannot reach a response body or a log line by accident; the audit log records the method and path of each save, test and turn-on, never a body.
- **The seam.** `SecretSource` (`read`, `stamp`, `write`) is the only way the settings screens touch secrets. `SealedSecrets` is the one adapter today. An OpenBao (or Vault) adapter can implement the same trait later, reading a KV v2 mount with the host's AppRole, without changing the screens or the store layout above it. It is not built.
- **Live and restart.** Sign-in is held in a watch channel inside `AuthState`, so **Turn on** swaps the identity provider for the next sign-in without a restart. A single sign-on draft must first pass **Test sign-in**: discovery against the issuer, then a real authorisation round-trip in a new tab by the administrator who asked for it, recorded without starting a session. Connections build adapters once at start, so a saved connection waits for a restart; the admin-only restart button makes the server stop with exit status 75, which systemd's `Restart=on-failure` turns into a restart.
- **No lock-out.** The emergency administrator named in `studio.toml` is created at start and is the only account allowed a password sign-in while single sign-on is on. If a saved single sign-on cannot start (the provider is unreachable at boot), the server logs it and falls back to passwords, and the Sign-in screen says so.
- **Permission.** One permission, `settings.manage`, guards every settings route. Only Admin holds it, and the startup check gives Admin any permission no role holds.

## 9. Security

| Threat | Control |
|---|---|
| A student uses a cluster token to reach other namespaces | Students never receive one. The REVA AI Studio service account is the only cluster identity and is namespace-scoped. |
| A student fakes a score | Scores come only from the server-side grading run. |
| A notebook is used to attack REVA AI Studio or the cluster | On rivo: non-root user, no host directories except the student's home volume, no Docker socket, a Docker network that reaches only the gateway and the package mirror (not Postgres, not the hub's API, not the host), memory, CPU and process-count limits, read-only root filesystem. In the cluster: the same, plus no service account token and a NetworkPolicy. |
| A fine-tune pod escapes | The current aiDAPTIV pod runs `privileged: true`. REVA AI Studio does not start privileged pods for students. Researcher use of that image stays admin-started until MiPhi provides a non-privileged image **[verify]**. |
| Lab tokens are replayed | Short-lived, bound to user and lab, revoked when the notebook stops. |
| One student starves a class | Per-student in-flight limit, per-lab caps, priority classes. |
| Cross-site request forgery | Same-site cookies, and a custom header required on writes. |
| Server-side request forgery through the proxy | The proxy builds upstream URLs from fixed bases and validated path segments; it never forwards to a host taken from the request. |
| Secrets in logs | Secrets are `SecretString` and never implement `Display`. |
| Unrecorded admin action | Every write goes through the audited router; a structure test fails the build if a route is mounted outside it. |

Personal data held: name, university id, email, cohort, scores, prompts sent in labs. Prompt text is not stored: the gateway writes counts and timings only, and chat has no store. A submitted notebook can contain prompts the student typed in it, and it is kept with the file store **[verify retention with the university's policy]**.

## 10. Operations

| Topic | Design |
|---|---|
| Health | `/healthz` (process), `/readyz` (database and each adapter, with which one is failing) |
| Metrics | REVA AI Studio exports its own Prometheus metrics: request rate and latency per plugin, queue depth, gateway wait, job runner lag |
| Logs | Structured JSON through `tracing`, one request id from nginx to the upstream call |
| Degraded modes | Router down: gateway answers 503 with a clear message, labs stay open for reading. Hub down: notebooks plugin reports it, grading queues. Rancher down: bookings stay recorded, starts are retried, nobody loses hours. |
| Backup | Nightly Postgres dump and file-store sync with `studio-backup`; restore rehearsed in Wave 5 |
| Releases | One versioned container image and one binary; migrations run at start-up and each has a tested down migration |

## 11. From rivo to production

Everything that differs between environments is in one file:

```toml
[server]
public_url = "https://rivo.race.reva.edu.in"

[identity]
adapter = "oidc"
issuer = "https://login.microsoftonline.com/<tenant>/v2.0"
client_id = "..."
client_secret_file = "/etc/reva-studio/oidc_secret"

[cluster]
base_url = "https://aistudio.reva.edu.in"
kubernetes_path = "/k8s/clusters/local"
token_file = "/etc/reva-studio/rancher_token"

[inference]
adapter = "vllm_router"
student_path = "/student/v1"
researcher_path = "/researcher/v1"

[notebooks]
adapter = "jupyterhub"
hub_path = "/jupyter"

[plugins]
enabled = ["people", "labs", "grading", "gateway", "notebooks", "booking", "finetune", "monitoring"]
```

Moving after IT approval means: provision the production host, restore the database dump and file store, write a new `studio.toml`, register the new redirect URL with the identity provider, point DNS. The IT handover pack (WP-54) lists the ports, accounts, data held and the runbook.

## 12. Performance budget

| Path | Budget | How it is met |
|---|---|---|
| Page navigation | under 200 ms server time at p95 | Indexed queries, no N+1; each list endpoint is paginated |
| Gateway overhead | under 20 ms added before the first token | Admission is one indexed query and an in-memory counter; streaming is pass-through |
| Class of 60, one lab | p95 under 30 s, 95 % success | Caps, queue, warm-up, prefix cache; proven by the load test in WP-50 |
| 300 students active at once (2,000 in a day) | p95 under 30 s | One 14B teaching model on a whole GPU; see section 13 |
| Booking transition | under 100 ms | One transaction |
| Notebook start | under 60 s | Pre-pulled image on the nodes that host notebooks |

## 13. Capacity: 2,000 students in a day

These are estimates from model size and typical serving speed on this class of GPU. Nothing here has been load-tested; WP-50 must confirm it.

On the shared model, GPU memory is set by the model and by the number of requests in flight at one instant, not by enrolment. A student in a lab sends a request about once a minute.

### 13.1 Load

| Step | Assumption | Result |
|---|---|---|
| Requests per student per day | about 40 (one 2-hour lab plus some tutor use) | 80,000 requests a day |
| Busiest hour | 20 % of the day's traffic | 16,000 requests, about 4.5 a second |
| Size of each request | 512 tokens in, 128 out (the gateway caps) | about 570 output tokens a second at peak |
| What one GPU delivers | a 14B model with batching, conservatively 1,500 output tokens a second | about 11 requests a second |
| Requests in flight at peak | 4.5 a second × about 5 seconds each | 20 to 25 at once |

Peak demand is under half of one GPU's throughput. At one request per student per minute, one GPU keeps p95 inside 30 s for roughly 300 students active at the same moment.

### 13.2 GPU memory for the teaching model

| Item | Memory |
|---|---|
| 14B model weights | about 30 GB |
| Working memory for 64 simultaneous requests, sized for retrieval labs (2,048 tokens in) | up to about 27 GB |
| Overhead | about 3 GB |
| **Needed** | **about 60 GB** |
| Reported as used by monitoring | about 86 GB, because vLLM reserves 90 % of the GPU up front |

### 13.3 All four GPUs on a full day

| Unit | Use | Memory |
|---|---|---|
| T0, Student GPU 0 (whole) | Teaching model for all 2,000 | 86 GB reserved, about 60 needed |
| S1 (24 GB) | Small model, embeddings, reranker, speech | about 20 GB |
| S2 (24 GB) | Vision or speech model for the class in session | up to 24 GB |
| S3, S4 (24 GB each) | Class fine-tuning pool (6.8) | up to 44 GB when busy |
| R3 (48 GB) | Researcher shared endpoint | about 35 GB |
| R1, R2, R4 (48 GB each) | Researcher sessions and queued jobs | 144 GB when busy |
| **Total** | | **about 360 of 384 GB allocated** |

Only T0, S1 and S2, roughly 130 GB reserved, serve the 2,000 students. The rest is booked training and research.

### 13.4 Limits

| Limit | Size | Consequence for the design |
|---|---|---|
| Private student GPU time | 2 bookable slices × 2-hour slots: about 20 bookings a day, up to about 40 with lending | 1 to 2 % of 2,000. Private GPU time stays by request and grant. |
| Notebook memory | Stage 1: rivo's RAM, about 60 students. Stage 2: 500 students in one slot × 1.5 GB = 750 GB of about 1,000 GB on the two workers | This is reached before GPU memory. Browser labs take no server memory; server labs get 1 GB by default. 2,000 a day needs stage 2. |
| One teaching model on one GPU | Single point of failure | Fallback: the same model on R3 with fewer simultaneous requests. |

### 13.5 Rules the platform enforces to hold these numbers

1. The labs plugin refuses a class slot that would put more than 300 students in GPU-backed labs at once (configurable).
2. The gateway keeps the caps and a set number of requests in flight per person; the rest wait their turn.
3. Live classes outrank tutor and playground traffic.
4. The notebooks plugin opens Year 1 and API-only labs in the browser, and sizes a server for the rest from the lab manifest, 1 GB by default.
5. Faculty are warned when a new deadline falls in an hour that already holds more than a set share of the day's submissions.

## 14. Decisions

| # | Decision | Reason | Alternative set aside |
|---|---|---|---|
| 1 | A new Rust workspace (axum, tokio, sqlx on Postgres) and a React and TypeScript web app | Each library is the most widely used and actively maintained choice in its category; a new codebase is written to the rules in BUILD_PLAN section 2 from the first commit | Reusing an earlier internal codebase whose architecture has not been reviewed |
| 2 | Core features compile in; extensions run out of process over a versioned HTTP protocol | Core keeps transactions and the latency budget; extensions can be written in any language, as with JupyterHub services, GitHub apps and Kubernetes webhooks | Shared libraries (one language, no stable ABI); WebAssembly components (Python and Node tooling not yet mature) |
| 3 | One migration history, tables owned by prefix | Backup and restore rely on it | A migration table per plugin |
| 4 | Postgres as job queue | One fewer service to run and back up | Redis, a broker |
| 5 | JupyterHub for server notebooks, piloted on rivo, then moved into the cluster | Per-user container isolation, limits and idle shutdown, maintained upstream; the pilot needs nobody else's permission | An in-process kernel runner on the host: no isolation, limits, idle shutdown or persistence |
| 9 | Browser notebooks (JupyterLite) for Year 1 and API-only labs | No server memory per student, which matters most for a large crowd | Server notebooks for every lab |
| 6 | Kueue for queue and lending | Open source, built for quota borrowing | Run:ai (licence, not installed) |
| 7 | Checkpoint and restart | Works with any training script | Pause to NVMe (not available on this cluster) |
| 8 | REVA AI Studio on rivo acts as the only edge | Same origin for the browser, cluster credentials stay server-side | Browser calling `aistudio.reva.edu.in` directly |

## 15. Open items to verify

1. Whether `/` on `rivo.race.reva.edu.in` is free for REVA AI Studio.
2. rivo's CPU, memory and disk (`nproc`, `free -g`, `df -h`), which set the size of the stage 1 notebook pilot, and whether Docker can be installed there.
3. The Entra group claims that distinguish students, faculty and researchers (the provider itself is confirmed).
4. MiPhi agreement to: a service account, JupyterHub in the cluster for stage 2, the 24 GB MIG layout, Kueue, router keys.
5. The 24 GB MIG profile on the RTX PRO 6000 Blackwell (`nvidia-smi mig -lgip`).
6. No GPU operator or MIG manager is installed (device plugin only), so changing `worker-2` GPU 0 to 4 × 24 GB is a manual change on the node, and keeping it after a reboot needs the same mechanism as `worker-1` (RUNBOOK 9.8).
7. Add a ServiceMonitor for the vLLM engines and routers; Prometheus has no `vllm:*` series today, so latency panels have no source.
8. Settled on 3 December: `POST /v1/embeddings` with `bge-small-en-v1.5` answers 200 on both routers, and the gateway serves it at `/api/gateway/v1/embeddings`.
9. Whether the path between rivo and `aistudio.reva.edu.in` stays on campus or crosses the internet; it affects latency and what IT must allow.
10. Number of enrolled students per semester, to size storage and the hour grants.
11. Data-retention rule for prompts and submissions.

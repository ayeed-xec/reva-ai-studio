# REVA AI Studio — Build Plan for Agents

Read [ARCHITECTURE.md](ARCHITECTURE.md) first. This file tells a coding agent exactly what to build, in what order, and how its work is judged. The clickable prototype `docs/prototype/REVA_AI_Lab_Portal.html` (68 screens; open it in a browser and use the role switcher at the bottom) is the reference for what each screen shows.

![Build waves](diagrams/09-build-waves.svg)

## 1. How agents work on this repository

1. One work package (WP) is one branch and one pull request. Do not combine packages.
2. Before writing, read the documents and files named under "Read first" and, once one exists, a module of the same kind. Match it.
3. Start from a failing test that states the behaviour. Finish when every acceptance line is a passing test or a recorded manual check.
4. Run the full gate (section 3) locally before opening the pull request. Paste the gate output in the description.
5. If a package needs something outside its "Touches" list, stop and say so in the pull request instead of widening the change.
6. If a fact about the cluster is missing, build against the port and its fake, and add the question to `docs/OPEN_QUESTIONS.md`. Never guess a cluster path or resource name into production code; it goes in configuration.
7. Never put a credential in the repository, a test, a fixture or a log line.
8. A deliberate shortcut is recorded in the pull request description, with its limit and when to revisit it. It is never recorded as a code comment.
9. Commits use the repository owner's git identity. Commit messages and pull request descriptions carry no co-author lines and no tool attribution.

## 2. Quality bar

The reader of this code should conclude that one careful team wrote it. The rules below are what reviewers reject on.

### 2.1 Both languages

- Code has **zero comments**. Names, types and tests carry the meaning. If a block needs explaining, it needs a better name or a smaller function. Explanations of why belong in the pull request and in `docs/`.
- One way to do each thing. Before adding a helper, search for one. Before adding a dependency, check the workspace manifest and `web/package.json`.
- Names come from the domain: `Booking`, `Slice`, `Grant`, `ClassSlot`, `Submission`. Not `Manager`, `Helper`, `Util`, `Data`, `Info`, `Handler2`.
- No dead code, no commented-out code, no `TODO`, no unused parameters kept "for later", no feature flags without a second value in use.
- No placeholder behaviour: no handler that returns canned data, no `unimplemented!`, no button that does nothing. A feature is present and working, or absent.
- Functions do one thing and fit on a screen. Files stay under about 400 lines; split by responsibility, not by size.
- Errors say what failed and what the person can do. No "Something went wrong".
- Tests are named for behaviour (`releases_slot_when_holder_misses_check_in`), set up only what they need, and assert on outcomes rather than on calls.

### 2.2 Rust

- `#![forbid(unsafe_code)]` in every new crate. `cargo clippy --workspace --all-targets -- -D warnings` with `clippy::pedantic` enabled. An allowance is set once in the workspace `Cargo.toml`, with its reason in the pull request.
- No `unwrap`, `expect`, `panic!`, indexing that can panic, or `as` numeric casts outside tests. Use `?`, `TryFrom`, and checked arithmetic.
- Errors are `thiserror` enums per crate. `anyhow` appears only in `main`. Each error maps to one HTTP status in one place (`studio-server/src/error.rs` pattern).
- Make wrong states unrepresentable: newtypes for ids (`BookingId`, `SliceId`, `UserId`), enums for states, `NonZeroU32` and bounded types for caps, a `TimeSlot` type that cannot have `end <= start`.
- Domain rules are pure functions with no I/O and no clock; they take `now` as an argument.
- SQL lives only in `store.rs`, uses `sqlx::query_as!` checked queries, and every multi-step change is one transaction opened in `service.rs`.
- Async code never holds a lock across an `.await`, never blocks the runtime, and puts a timeout on every outbound call.
- Public items in `studio-plugin` and `studio-ports` have rustdoc with one example, since those two crates are the contract. This is documentation, not commentary, and is the only prose in source files.

### 2.3 React and TypeScript

- `strict` TypeScript, no `any`, no non-null `!`, no `@ts-ignore`.
- Server state through TanStack Query only; no fetched data copied into Zustand or component state. Zustand is for session and shell state.
- API types are generated from the server's OpenAPI document. Do not hand-write a response type.
- Components are presentational or data-owning, not both. A page composes; it does not contain fetch logic inline.
- Use the UI kit in `web/src/ui/` (built in WP-04) and the tokens in `docs/DESIGN.md`. No new colour, radius, shadow or font. No inline style objects.
- Every interactive element is reachable by keyboard, has a visible focus state and an accessible name. Every table has headers. Every status uses text as well as colour.
- Every screen handles loading, empty, error and permission-denied states explicitly.
- Copy is plain and specific: "Booked S3, Thursday 14:00 to 16:00", not "Success!".

### 2.4 Things that mark code as machine-written, and are rejected

Narrating comments. Banner separators. Defensive checks for conditions the types already exclude. Wrapper functions that only forward. Traits with a single implementation and no fake. Config options nobody sets. Re-exporting everything from `lib.rs`. Tests that restate the implementation. Duplicate near-identical handlers. Inconsistent naming between a table, its struct and its JSON. Emoji and exclamation marks in interface text. Lorem-style seed data in production paths.

## 3. The gate

Every pull request passes all of these; CI runs the same commands (WP-00).

```bash
cargo fmt --all --check
```

```bash
cargo clippy --workspace --all-targets -- -D warnings
```

```bash
cargo test --workspace
```

```bash
cargo deny check
```

```bash
npm --prefix web run lint && npm --prefix web run typecheck && npm --prefix web test && npm --prefix web run build
```

Plus the structure tests added in WP-01: no plugin-to-plugin dependency, no SQL for another plugin's tables, no route without a permission, no route outside the audited router, and a check that fails on comment lines in new Rust and TypeScript source (rustdoc on `studio-plugin` and `studio-ports` public items excepted).

Definition of done for any package: acceptance lines pass, gate passes, migrations have working down files, the OpenAPI document is regenerated, the relevant screen matches the prototype's content and states, and the pull request lists what was not done.

## 4. Repository layout after the build

```text
crates/
  studio-server/        host binary
  studio-auth/          sessions, OIDC, personas, permissions, secrets
  studio-db/            pool, migrations, TestDb, job queue, event outbox
  studio-plugin/        core plugin contract
  studio-ports/         traits, value types, fakes
  studio-compute/       ComputeProvider and Kubernetes implementation
  studio-cluster/       adapters for gpu.reva.edu.in
  studio-observability/ studio-backup/
  plugins/
    studio-people/ studio-labs/ studio-grading/ studio-gateway/
    studio-notebooks/ studio-booking/ studio-finetune/ studio-monitoring/
sdk/
  python/ typescript/ rust/   extension SDKs and example extensions
spec/
  plugin-protocol/      manifest JSON Schema, webhook and token specification, protocol OpenAPI
web/src/
  plugins/<id>/         pages, components, manifest per plugin
  plugins/index.ts      the only list of plugins
deploy/
  rivo/                 systemd units, nginx site, studio.toml example, install script
  rivo/jupyterhub/      stage 1 hub: jupyterhub_config.py, notebook image, Docker network
  cluster/              stage 2 JupyterHub values, Kueue queues, NetworkPolicy, RBAC for the service account
docs/reva-studio/       this folder
```

The workspace `members` is `["crates/*", "crates/plugins/*"]`.

## 5. Work packages

Format: **Goal** · **Read first** · **Touches** · **Build** · **Accept**.

### Wave 0 — Foundations

**WP-00 CI gates.**
Goal: the gate in section 3 runs on every pull request.
Read first: workspace `Cargo.toml`, `web/package.json`.
Touches: `.github/workflows/`, `deny.toml`, `web` lint and typecheck scripts.
Build: one workflow with Rust and web jobs and a Postgres service for `TestDb`; `cargo deny` configuration; ESLint with the TypeScript strict rule set if not present.
Accept: a pull request with a formatting error, a Clippy warning or a failing test is blocked.

**WP-01 Plugin host.**
Goal: `studio-server` builds its API from a registry of plugins.
Read first: ARCHITECTURE sections 3, 4.1, 4.2 and 9.
Touches: new `studio-server`, `studio-db`, `studio-plugin`, `studio-observability`.
Build: the host binary (configuration from `studio.toml`, structured JSON logs with a request id, `/healthz` and `/readyz`, one error type with one HTTP mapping, an audit layer that records every write, Prometheus metrics), the Postgres pool with migrations and `TestDb`. Then `Plugin`, `PluginState`, `Permission`, `NavEntry`, `JobHandler`, `Subscription`, `Clock`, `EventBus` (in-process, typed), `JobQueue` (Postgres, `SKIP LOCKED`, retries with backoff, idempotency key). Registry in `studio-server` that mounts each plugin under `/api/<id>` inside the audited router. A structure test that fails when a route is mounted outside the audited router. `authorize(Permission)` extractor. `GET /api/shell/nav`. The structure tests named in section 3. A `studio-sample` plugin used only by tests.
Accept: the sample plugin's route is reachable, audited and permission-checked; a route mounted outside the registry fails the build; a job that fails twice succeeds on the third run and runs once; an event published in one plugin reaches a subscriber in another without a crate dependency between them.

**WP-02 Ports and fakes.**
Goal: every external system has a trait and a fake.
Read first: ARCHITECTURE section 4.4.
Touches: new `studio-ports`, `studio-compute`.
Build: `IdentityProvider`, `InferenceBackend` (streaming), `NotebookRuntime`, `MetricsSource`, `BlobStore`, `Notifier`, with value types and error enums; fakes behind the `fakes` feature, each able to inject failure and latency. `ComputeProvider` in `studio-compute` covering nodes and sessions, plus what booking needs (`create_workload`, `delete_workload`, `list_workloads` by label) with a fake.
Accept: each fake has a contract test suite that the real adapter will also run (WP-10 to WP-13).

**WP-03 Personas and sign-in.**
Goal: four personas, permission checks by name, OIDC sign-in.
Read first: ARCHITECTURE sections 8 and 9.
Touches: new `studio-auth`, a users migration in `studio-db`.
Build: sessions in secure, same-site, HTTP-only cookies; local accounts with argon2 for the development host; OIDC sign-in with PKCE against Microsoft Entra ID; `Persona` and its permission sets; group-claim mapping in configuration; `SecretString` and file-based secrets. If `studio-db` is not on `main` yet, ship the library and its migration file, and wire the routes in a follow-up once WP-01 merges.
Accept: each persona reaches only its permitted routes (table-driven test over every registered route); an unmapped group is refused with a message naming who to contact.

**WP-04 Web shell.**
Goal: the React app is a shell plus plugin manifests.
Read first: `docs/DESIGN.md`, the prototype in `docs/prototype/`.
Touches: `web/`.
Build: a Vite app with React 18, TypeScript, React Router, TanStack Query, Zustand, Tailwind and Vitest; the UI kit in `web/src/ui/` from the design tokens; `StudioPlugin` manifest type, `plugins/index.ts`, lazy routes, navigation from `/api/shell/nav`, generated API client, shared state components (loading, empty, error, denied), REVA branding as tokens.
Accept: adding a manifest adds a page and a nav item with no other file changed; a student build does not fetch admin chunks; keyboard-only navigation of the shell works.

Gate 0: the host boots with the sample plugin, on a laptop, with every adapter faked.

### Wave 1 — Cluster adapters

Each package implements one port in `studio-cluster`, runs the WP-02 contract suite against a recorded fixture, and has an opt-in live test (`--features live`, credentials from the environment) that only reads.

**WP-10 Rancher Kubernetes.** Point `KubernetesProvider` at `<base_url>/k8s/clusters/local` with a bearer token from a file. List GPU nodes with their MIG resources; create, read and delete labelled workloads in the allowed namespaces. Accept: a 401 or 403 is reported as a configuration problem naming the missing permission; no call can target a namespace outside the configured list.

**WP-11 vLLM router.** Streaming chat, completions, embeddings and model list for both tiers. Timeouts, one retry on connect failure only, never on a started stream. Accept: a stream cancelled by the client is cancelled upstream within one second; tokens are forwarded as they arrive.

**WP-12 Prometheus.** Instant and range queries through the Rancher service proxy; typed results for the GPU and vLLM metrics REVA AI Studio uses, with the PromQL in one module. Accept: all four GPUs are returned keyed by node and index; a missing series is "no data", not zero.

**WP-13 JupyterHub client and rivo pilot.** Hub REST client: ensure user, start and stop server, mint and revoke a user token, read activity. `deploy/rivo/jupyterhub/`: hub as a systemd unit on `127.0.0.1`, DockerSpawner, one notebook image with the lab libraries pre-installed, a Docker network that reaches only the gateway and the package mirror, memory, CPU and process limits, idle culler, home volumes. Accept: on a host built like rivo, a server starts with a lab bundle mounted and stops when idle; from inside a student container, Postgres, the hub API, the Docker socket and the host's files are unreachable; the client's contract suite passes against this hub.

**WP-14 Extension host.** The plugin protocol `v1` in `spec/plugin-protocol/` (manifest JSON Schema, request-token and webhook-signature specification, OpenAPI for the host endpoints extensions call), and its host side in `studio-server`: install and approval flow, manifest validation, the `/api/ext/<id>` proxy with the signed request token, installation tokens, per-installation key-value store, webhook delivery from the outbox, scheduled callbacks, health polling, admin screen. Accept: an extension cannot call a host API outside its approved permissions; a webhook with a bad signature or an old timestamp is rejected by every SDK; a down extension's routes answer "unavailable" without affecting core routes; every proxied call is in the audit log.

**WP-15 Extension SDKs and examples.** Python, TypeScript and Rust SDKs in `sdk/`: verify request tokens and webhook signatures, typed API client generated from the OpenAPI document, local runner with a fake host. One example extension each in Python and TypeScript that adds a page, a route and an event subscription. Accept: both examples install on a development host and pass the same protocol conformance suite; the suite is published in `spec/plugin-protocol/` for other languages.

Gate 1: contract tests pass for all four adapters; an example extension in Python and one in TypeScript install and run; the read-only live tests pass against `gpu.reva.edu.in` once a service token exists.

### Wave 2 — Teaching core

**WP-20 People** (`studio-people`). Cohorts, enrolments, CSV roster import with a dry run and a row-level error report, faculty-to-cohort assignment. Screens: Admin users and roles, batches. Accept: importing the same roster twice changes nothing; a faculty member sees only their cohorts.

**WP-21 Labs** (`studio-labs`). Lab bundles and versions in the blob store, manifest with rung and caps, assignments, class slots, the capacity check (Ready, Reserved, Conflict). Screens: Faculty builder, Student lab list and lab page. Accept: publishing a lab whose rung conflicts with another class in the same slot is refused with the conflicting class named; a published version is immutable.

**WP-22 Gateway** (`studio-gateway`). `/api/gateway/v1` in the OpenAI shape, lab tokens, caps, in-flight limit, priority queue, usage rows, warm-up job, admin settings. Screens: Student playground, Admin models and caps. Accept: with the fake backend at fixed speed, 60 simulated students finish inside the budget and a playground user never delays a live-class user; overhead before the first token is under 20 ms; an over-cap request is clamped, not rejected.

**WP-23 Notebooks** (`studio-notebooks`). Launch by the lab manifest: in the browser (JupyterLite with the lab bundle and a client for the gateway) or on a server (the hub). Reverse proxy for HTTP and WebSocket with the hub token added server-side, stop and idle handling. Screen: Student notebook. Accept: a Year 1 lab opens and runs with no server started; the browser never receives a hub token; a path outside `/jupyter/user/<own name>/` is refused; a lab call from the notebook reaches the gateway with the right lab id.

**WP-24 Grading** (`studio-grading`). Submission, grading job in a clean container (Docker on rivo, a pod in the cluster), stored executed notebook and check results, faculty review and override with a reason, grade release, CSV export. Screens: Student submit and result, Faculty review. Accept: a submission that edits its own outputs scores the same as its re-run; a job that exceeds the time limit is reported as such; an override is in the audit log with the reason.

Gate 2: a scripted class of 60 completes one lab end to end against fakes, then once on rivo with real notebooks (stage 1) and the real inference routers.

### Wave 3 — GPU allocation

**WP-30 Slices** (`studio-booking`). `gpu_slices` seeded from configuration, reconcile job, drift report. Screen: Admin GPU allocation (slice cards per node). Accept: a pod on a slice with no booking appears as drift and is not deleted.

**WP-31 Booking.** The state machine as a pure function with property tests, the exclusion constraint, the booking clock, check-in that starts the workload, standby queue. Screens: Student book GPU, Researcher home. Accept: two simultaneous requests for one slot yield exactly one booking; no-show at 15 minutes and idle at 20 minutes behave as in the lifecycle diagram under a fake clock; hours charged equal minutes held.

**WP-32 Requests and grants** (in `studio-people`). Request, endorsement, approval of an hour block with slice size and expiry, balance. Screens: Student request, Admin approvals. Accept: a booking that would exceed the balance is refused with the remaining hours stated; an expired grant cannot be booked against.

**WP-33 Queue.** Queued jobs for researchers through Kueue, checkpoint directory convention, restart from last checkpoint, whole-GPU night and weekend windows by approval. `deploy/cluster/kueue/`. Screen: Researcher experiments. Accept: a job larger than 48 GB is refused with the alternatives named; a stopped job resumes from its checkpoint.

**WP-34 Lending.** Borrowing across pools with five-minute reclaim, admin switch, record of every loan. Accept: a borrowed job is stopped no earlier than five minutes after notice and its owner pool's booking starts on time.

Gate 3: a booking survives no-show, idle reclaim and lending in an automated scenario on the real cluster.

### Wave 4 — Operations

**WP-40 Monitoring** (`studio-monitoring`). All four GPUs by node, units mapped onto them, gateway latency and queue, firing alerts with acknowledge. Screen: Admin monitoring. Accept: unplugging the metrics fake shows "no data" per panel, not zeros.

**WP-41 Admin console.** Settings, model catalogue (read from the router, switch requested as an audited task for the cluster admin), audit log viewer with filters and export. Accept: every admin write appears in the audit viewer.

**WP-42 Notifications.** Templates, SMTP and Teams adapters, per-person preferences, delivery as jobs with retry. Accept: a failed delivery is retried and never blocks the action that caused it.

**WP-43 Live class.** Faculty view of a running class: who is in, progress per student, queue depth, raise or lower caps for this slot. Accept: figures match the usage and submission tables.

**WP-44 Fine-tune** (`studio-finetune`). Job specs from templates (LoRA, QLoRA), runs inside a booking or the queue, metrics and artefacts through run tables of its own. Students: small models in the class pool, four 24 GB MIG instances on `worker-2` GPU 0, packed by a memory estimate in a fair queue with lab windows, no booking. Accept: no student path can start a privileged pod; a research run outside a booking is refused; a class run that does not fit the memory budget is refused with the reason.

**WP-45 Notebooks in the cluster (stage 2).** Install the hub in `reva-notebooks` with KubeSpawner from `deploy/cluster/jupyterhub-values.yaml`: CPU-only profiles on the GPU workers' CPUs, idle culler, no service account token, NetworkPolicy, Longhorn home volumes. Copy home folders from rivo. Switch `hub_url` in `studio.toml`. Accept: no REVA AI Studio code changes; every home folder arrives intact; the Gate 2 class of 60 passes again, then 300 simulated students with WP-50.

Gate 4: an admin sees all four GPUs live and can trace any GPU-hour to a person; notebooks run in the cluster.

### Wave 5 — Release

**WP-50 Load test.** A scripted class of 60, then 300 simulated students (the 2,000-a-day case in section 13 of the architecture document), against rivo and the real cluster; report p50, p95, success rate, queue wait, GPU memory. Accept: p95 under 30 s and at least 95 % success, or a written finding with the limiting factor.

**WP-51 Security review.** Walk the threat table in the architecture document and attach evidence for each control; dependency audit; a check that no secret appears in logs at debug level. Accept: no open high finding.

**WP-52 Deploy to rivo.** `deploy/rivo/`: systemd unit, nginx site, example `studio.toml`, an idempotent install script, smoke test. Accept: a fresh host reaches a passing `/readyz` by following the README only.

**WP-53 Backup and runbook.** Scheduled backup, a restore rehearsal onto a second database, runbook for the degraded modes in the architecture document. Accept: restore produces a working REVA AI Studio with the same row counts.

**WP-54 IT handover.** One document: ports, accounts and their scopes, data held and retention, the production `studio.toml`, cut-over and roll-back steps. Accept: IT can answer "what does this system reach and what can reach it" from the document alone.

## 6. Parallel work and order

Inside a wave, packages touch different crates and can be built by separate agents at once. Two rules prevent collisions: migrations are numbered by the package that merges first (rebase and renumber before merge), and only WP-01 and WP-04 edit the two registry files' structure; later packages add one line each.

Wave 2 can start against fakes as soon as Gate 0 passes; it does not wait for the cluster. Waves 1 and 3 are the ones that depend on answers from MiPhi and IT.

## 7. What must come from people, not agents

| Needed | From | Blocks |
|---|---|---|
| Rancher service account and token, scoped as in the architecture document | MiPhi / IT | Gate 1 live tests |
| Router keys for REVA AI Studio | MiPhi | WP-11 live, Gate 2 on the cluster |
| JupyterHub in the cluster, Kueue, 24 GB MIG layout | MiPhi | WP-45, Wave 3 on the cluster |
| OIDC application registration and group claims | IT | Real sign-in (local accounts until then) |
| Whether `/` on rivo is free; host size; Docker on rivo | IT / RACE | WP-13 pilot size, WP-52 |
| Student numbers, retention rule | Academic office | Storage sizing, WP-51 |

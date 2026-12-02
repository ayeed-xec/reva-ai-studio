# REVA AI Studio: releases

Work is delivered as five releases. Each release is tagged `v0.N.0`, deploys to the development host (rivo) and can be demonstrated to stakeholders. Work package (WP) numbers refer to [BUILD_PLAN.md](BUILD_PLAN.md).

The live "What's built" page in the product reads the table below, so stakeholders can see progress without asking.

## Release summary

| Release | Tag | Theme | Work packages | Demo |
|---|---|---|---|---|
| R0 | v0.1.0 | MVP: sign in, chat, GPU monitoring | WP-00 to WP-04, WP-10 to WP-12, WP-15, WP-16, WP-52a | Sign in with REVA Entra, chat with the student model, see all four GPUs live, list users, see release status |
| R1 | v0.2.0 | Teaching core | WP-13, WP-14, WP-20 to WP-24 | Faculty publishes a lab, students run it in a notebook with the model gateway, submit, faculty grades |
| R2 | v0.3.0 | GPU allocation | WP-30 to WP-34 | Researcher books a GPU slice, checks in, runs a queued job; admin sees allocation and loans |
| R3 | v0.4.0 | Operations | WP-40 to WP-45 | Admin monitoring with alerts, audit viewer, notifications, live class view, fine-tune, notebooks in the cluster |
| R4 | v1.0.0 | Hardening and release | WP-50 to WP-54 | Load test report, security review, backup and restore rehearsal, IT handover |

## R0: MVP (v0.1.0)

Goal: a stakeholder opens rivo, signs in and sees real work running against the real cluster.

Scope:
- Entra sign-in and local fallback accounts (WP-03).
- Home page with the signed-in person's persona and navigation (WP-04).
- Chat with the student model through the vLLM router adapter (WP-11), streaming.
- Model list from the router.
- Monitoring page with all four GPUs, memory, utilisation, temperature and power, from Prometheus (WP-12).
- Admin users page.
- "What's built" page listing releases and their state (this file).
- WP-16 wires the adapters into the host and the screens into `web/`.
- WP-52a brings the rivo deployment forward from WP-52 so R0 can be shown live: release build, systemd unit, Postgres, nginx site, tag-triggered deploy workflow.

Not in R0: labs, notebooks, grading, booking, notifications, extensions UI.

Exit criteria: CI green on `main`; `/readyz` passes on rivo; a student signs in, chats and sees tokens stream; an admin sees four GPUs with live numbers; "What's built" shows R0 as released.

## R1: teaching core (v0.2.0)

Goal: one class can run a lab end to end.

Scope: JupyterHub client and rivo pilot (WP-13), extension host (WP-14), people (WP-20), labs (WP-21), gateway (WP-22), notebooks (WP-23), grading (WP-24).

Exit criteria: Gate 2 passes on rivo with real notebooks.

## R2: GPU allocation (v0.3.0)

Goal: researchers book and queue GPU time; admins see and control allocation.

Scope: slices (WP-30), booking (WP-31), requests and grants (WP-32), queue (WP-33), lending (WP-34).

Exit criteria: Gate 3 passes against the real cluster.

## R3: operations (v0.4.0)

Goal: the system can be run by IT without the builders.

Scope: monitoring (WP-40), admin console (WP-41), notifications (WP-42), live class (WP-43), fine-tune (WP-44), notebooks in the cluster (WP-45).

Exit criteria: Gate 4 passes: an admin traces any GPU-hour to a person; notebooks run in the cluster.

## R4: hardening and release (v1.0.0)

Goal: ready for the full student body.

Scope: load test (WP-50), security review (WP-51), deploy to rivo (WP-52: idempotent install script and fresh-host README on top of WP-52a), backup and runbook (WP-53), IT handover (WP-54).

Exit criteria: no open high security finding; p95 under 30 s with at least 95 % success at 300 simulated students, or a written finding; restore rehearsal passes.

## Work package added for the MVP

**WP-16 R0 wiring.**
Goal: the MVP screens work against the real adapters.
Read first: ARCHITECTURE sections 3, 4.4 and 11; the WP-10 to WP-12 module APIs.
Touches: `studio-server` plugin registration, a `studio-chat` and a `studio-monitoring` plugin crate under `crates/plugins/`, `web/src/plugins/`, a releases endpoint.
Build: wire the vLLM adapter as `InferenceBackend`, the Prometheus adapter as `MetricsSource` and the Kubernetes adapter as `ComputeProvider` in the host from configuration; a chat page with streaming; a models page; a monitoring page with four GPU cards; an admin users page; a "What's built" page that reads releases from a configuration file.
Accept: with fakes the host serves all five screens in tests; with real adapters configured, the same screens work against `gpu.reva.edu.in`.

## Who builds each package

The cheapest model that should get a package right first time. A redo costs more than the price difference.

| Packages | Model | Why |
|---|---|---|
| WP-14 extension host | Opus | Security boundary: token signing, permission scoping, proxy |
| WP-16 R0 wiring | Sonnet | Wiring existing adapters and screens against a fixed contract |
| deploy/rivo | Sonnet | Configuration and scripts, reviewed before any live change |
| WP-20, WP-21, WP-24 | Sonnet | CRUD plugins and screens following existing patterns |
| WP-22 gateway | Opus | Latency budget, fairness queue, caps under concurrency |
| WP-23 notebooks | Opus | Reverse proxy with server-side hub tokens and path isolation |
| WP-30, WP-32, WP-34 | Sonnet | Reconcile, grants and lending follow the booking design |
| WP-31 booking, WP-33 queue | Opus | Concurrency, state machine, exclusion constraint, preemption |
| WP-40 to WP-43 | Sonnet | Screens and adapters over existing data |
| WP-44 fine-tune, WP-45 cluster notebooks | Sonnet | Templates and Helm values; privileged-pod check reviewed by Opus subagent |
| WP-50, WP-52 to WP-54 | Sonnet | Scripts and documents |
| WP-51 security review | Opus | Threat walk-through needs judgement |
| Attribution scans, CI log triage, PR summaries | Haiku subagent | Read-only checks |

## Deployment

`deploy/rivo/` holds the release build, a systemd unit, a Postgres setup script, an nginx site and a tag-triggered GitHub Actions deploy workflow. Switching rivo from the previous application to REVA AI Studio is a manual step that needs explicit approval; see `deploy/rivo/README.md`.

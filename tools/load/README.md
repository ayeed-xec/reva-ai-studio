# studio-load

`studio-load` plays a class of simulated students against a running REVA AI Studio host and reports whether the class stayed inside the performance budget in section 12 of [ARCHITECTURE.md](../../docs/ARCHITECTURE.md). It is the tool for WP-50 in [BUILD_PLAN.md](../../docs/BUILD_PLAN.md).

It is a Rust binary in the workspace, so the same gate (format, Clippy, tests, `cargo deny`) covers it. It reuses the HTTP stack the host already depends on, and CI needs nothing beyond a Rust toolchain to run it.

## What one student does

1. Arrives at a point spread evenly across `ramp_seconds`, then signs in with a local account (`POST /api/auth/local/sign-in`).
2. If the scenario names a lab, opens it (`POST /api/notebooks/sessions`) and receives a lab token.
3. Every `ask_every_seconds`, for `rounds` rounds, asks the student chat model a question and reads the streamed answer to the end (`POST /api/chat/completions`). With a lab open, it also asks the same question through the model gateway with the lab token (`POST /api/gateway/v1/chat/completions`). It waits out each `429` for as long as `Retry-After` says.

Before the class starts, the first account signs in, lists the chat models and, if a lab is named, runs the lab flow once. If any of these fail, nothing else runs and the error names the cause. If the lab routes answer `404 not_found`, which they do until the R1 labs, notebooks and gateway work merges, the lab flow is skipped. The report says it was skipped and names the missing route.

## What it reports

For each flow (sign-in, lab open, chat, lab call):

| Column | Meaning |
|---|---|
| requests, success | How many were made, and the share that succeeded |
| p50, p95 | Time from sending the request to the end of the answer |
| first p50, first p95 | Time to the first streamed token, the wait a student sees |
| queue p50, queue p95 | Time spent waiting behind `429` answers before the gateway admitted the request |

Below the table come the failure reasons with their counts, then one line per threshold marked `pass` or `FAIL`. The tool exits with status 0 when every threshold is met and 1 otherwise. When the scenario sets `report`, the same figures are also written there as JSON.

GPU memory is not collected by the tool. Read it from the admin monitoring page or Grafana while the class runs.

## Scenario file

| Key | Meaning |
|---|---|
| `host` | Address of the host, for example `https://studio.example.org` |
| `class_size` | Number of simulated students; the accounts file needs at least this many accounts |
| `rounds` | Questions each student asks |
| `ramp_seconds` | Students arrive spread evenly across this many seconds |
| `ask_every_seconds` | Each student asks once per interval, timed from when they sit down; architecture section 13 assumes one a minute |
| `report` | Optional path for the JSON report |
| `[lab] id` | Optional lab to open; leave the table out to run sign-in and chat only |
| `[thresholds] max_p95_seconds` | Highest acceptable p95 for chat and lab calls |
| `[thresholds] min_success_percent` | Lowest acceptable success rate for every flow |
| `[thresholds] max_first_token_p95_seconds` | Optional highest acceptable p95 time to first token |

`scenarios/class-60.toml` and `scenarios/class-300.toml` hold the WP-50 acceptance thresholds: p95 under 30 s and at least 95 % success. `scenarios/fake-class-60.toml` and `scenarios/fake-class-300.toml` are the tighter CI versions, run against a host whose adapters are all fakes.

## Accounts file

The operator supplies one local account per simulated student:

```toml
[[account]]
username = "load-student-001"
password = "the password set for this account"

[[account]]
username = "load-student-002"
password = "the password set for this account"
```

Accounts are used in file order. Each must be distinct, because the gateway allows one request in flight per student. Keep the file outside the repository, readable only by you (`chmod 600`), and delete it after the run. The tool never prints a password.

## Running against a real host

The host must offer local sign-in (`[identity] adapter = "local"` in its `studio.toml`) with student accounts that match the accounts file. Each account is an `[[identity.accounts]]` entry with persona `student` and its own password file; the host creates missing accounts when it starts.

1. Build the tool:

   ```bash
   cargo build --release --bin studio-load
   ```

2. Copy `scenarios/class-60.toml` outside the repository and set `host` to the host's address. Add a `[lab]` table with a published lab's id once the R1 routes are live.

3. Run the class of 60:

   ```bash
   target/release/studio-load class-60.toml /secure/place/accounts.toml
   ```

4. If it passes, repeat with `scenarios/class-300.toml`.

A failed threshold is a finding, not a broken run. Record it for WP-50 with the report, the failure reasons, the GPU memory and queue depth seen on the monitoring page during the run, and the limiting factor.

## Running against fakes on your own machine

With Postgres running and `DATABASE_URL` pointing at an empty database:

```bash
SQLX_OFFLINE=true cargo build --release --bin studio-server --bin studio-load
```

```bash
tools/load/fake-host.sh 300 target/fake-host
```

```bash
target/release/studio-server target/fake-host/studio.toml
```

Then, in a second terminal:

```bash
target/release/studio-load tools/load/scenarios/fake-class-300.toml target/fake-host/accounts.toml
```

`fake-host.sh` writes a `studio.toml` that fakes inference and metrics, enables the chat plugin, and creates that many student accounts with random passwords. It also writes the matching accounts file. The host listens on `127.0.0.1:8787`.

## Drills

Three more scenarios run as subcommands. Each reads a drill file, a students accounts file and, where named, a staff accounts file, prints a table with p50, p95 and p99 per flow, and exits 1 when any threshold fails:

```bash
studio-load lab-day <drill.toml> <students.toml> <staff.toml>
studio-load ai-crowd <drill.toml> <students.toml>
studio-load booking-storm <drill.toml> <students.toml> <staff.toml>
```

| Drill | File | What it proves |
|---|---|---|
| `lab-day` | `scenarios/lab-day-2x100.toml` | Two labs of 100: sign-in, lab open, CPU notebook start, autosave every minute, check-my-work, GPU turns booked through the planner with no double booking |
| `ai-crowd` | `scenarios/ai-crowd-500.toml`, `scenarios/fake-ai-crowd-60.toml` | Notebook AI and chat under 500 users, with queue positions and latency percentiles |
| `booking-storm` | `scenarios/booking-storm.toml`, `scenarios/fake-booking-storm.toml` | Concurrent practice requests and lab previews: no double booking, only `calendar_conflict` or `practice_limit` refusals, previews book nothing |

A fourth drill talks to the model's OpenAI-compatible endpoint directly, not to the Studio host, and takes a token file in place of accounts:

```bash
studio-load agentic-ramp <drill.toml> <token-file>
```

| Drill | File | What it shows |
|---|---|---|
| `agentic-ramp` | `scenarios/agentic-ramp.toml` | How many simultaneous long agentic sessions (20 turns with tool calls and a growing context) the model serves, in steps of 25 to 400, with time to first token, tokens per second and prompt size per step; it stops at the first step that misses its limits and names the last good one |

The token file holds the endpoint's bearer token and nothing else; keep it outside the repository with mode 600. The report is the drill JSON with one more array, `steps`. Its keys, the procedure and how to read the table are in section 6 of [docs/load-tests-on-cluster.md](../../docs/load-tests-on-cluster.md).

For the first three drills, `[thresholds] min_success_percent` applies to every flow, and `[thresholds.max_p95_seconds]` maps a flow name to its p95 limit. Times may be RFC 3339 or `+<hours>h` from the start of the current hour. `make-accounts.sh` generates test accounts, and `watch-host.sh` is a read-only `/readyz` watcher for the failure drills. The full operator procedure, with the cluster thresholds, is [docs/load-tests-on-cluster.md](../../docs/load-tests-on-cluster.md). `fake-host.sh` takes `FAKE_STAFF` (generated teachers, written to `staff-accounts.toml`) and `FAKE_PLUGINS` (default `chat`).

# Load tests and drills on the cluster

This is the operator's script for proving REVA AI Studio on the real cluster behind `aistudio.reva.edu.in`. None of these results exist yet: every row in the results table below says **needs cluster** until an operator runs it and records the report. Do not copy fake-host figures into it.

The tool is `studio-load` in [tools/load](../tools/load/README.md). Earlier class runs are in [LOAD_TEST_REPORT.md](LOAD_TEST_REPORT.md). Operations steps referred to below are in [RUNBOOK.md](RUNBOOK.md) and [deploy/k8s/README.md](../deploy/k8s/README.md).

## Rules for every run

- Use generated accounts only (`*@loadtest.invalid`). Never real students, never real class lists.
- No secret goes in the repository or on a command line. Passwords live in files under a directory with mode 0700 outside the repository; the tool reads them from the file path you pass.
- Run in a quiet window: no class in session and no real booking on the planner calendar for the whole window, including the hours the drills book (check `GET /api/planner/calendar` for the window first, and pick another window if anything real is there). Tell the lab staff, and run the booking drills against test cohorts and test labs only. Every drill that books cancels its own bookings at the end (`cancel_after = true`); check the calendar afterwards. If cleanup fails, the tool prints the reservation ids it could not cancel; cancel those by hand on the planner page.
- Every patch and config change below restarts `studio-server` (a short outage for everyone), so make them inside the quiet window, never during a class.
- Give `make-accounts.sh` a new directory of its own each time. It makes the directory private (mode 0700) and refuses a directory that already has files, so never point it at a shared folder.
- A failed threshold is a finding, not a broken run. Record it with the JSON report.

## 0. Prepare

### 0.1 Build the tool

On the operator machine (not in the cluster):

```bash
cargo build --release --bin studio-load
export LOAD=/secure/reva-load           # outside the repository
mkdir -p "$LOAD" && chmod 700 "$LOAD"
```

### 0.2 Generate test accounts

```bash
tools/load/make-accounts.sh lt-student 500 student "$LOAD/students"
tools/load/make-accounts.sh lt-teacher 4 faculty "$LOAD/staff"
```

Each directory gets:

| File | Use |
|---|---|
| `accounts.toml` | Read by `studio-load`. Holds the passwords; never leaves `$LOAD`. |
| `identity-accounts.toml` | `[[identity.accounts]]` entries to add to the host's `studio.toml` (local sign-in, as in `deploy/k8s/studio.toml`). |
| `passwords/` | One file per account, for a Kubernetes secret mounted at `/var/run/reva-studio-load`. |
| `roster.csv` | `roll_number,name,email` class list for a test cohort. |

### 0.3 Load the accounts into the host

1. Create the secret from the password files (reads local files; nothing is printed):

   ```bash
   kubectl -n reva-studio create secret generic studio-load-accounts \
     --from-file="$LOAD/students/passwords" --from-file="$LOAD/staff/passwords"
   ```

2. Mount it into `studio-server` at `/var/run/reva-studio-load` (read-only) for the duration of the tests:

   ```bash
   kubectl -n reva-studio patch deployment studio-server --type json -p '[
     {"op":"add","path":"/spec/template/spec/volumes/-","value":{"name":"load-accounts","secret":{"secretName":"studio-load-accounts"}}},
     {"op":"add","path":"/spec/template/spec/containers/0/volumeMounts/-","value":{"name":"load-accounts","mountPath":"/var/run/reva-studio-load","readOnly":true}}]'
   ```

   Check that container 0 is `studio-server` first (`kubectl -n reva-studio get deployment studio-server -o jsonpath='{.spec.template.spec.containers[*].name}'`).

   This patch restarts `studio-server`.

3. Build the new configuration from the live ConfigMap, not from the repository file (the live one may hold settings the repository does not), and keep a backup of it:

   ```bash
   kubectl -n reva-studio get configmap studio-config -o yaml > "$LOAD/studio-config.backup.yaml"
   kubectl -n reva-studio get configmap studio-config -o jsonpath='{.data.studio\.toml}' > "$LOAD/studio.toml"
   cat "$LOAD/students/identity-accounts.toml" "$LOAD/staff/identity-accounts.toml" >> "$LOAD/studio.toml"
   kubectl -n reva-studio create configmap studio-config --from-file=studio.toml="$LOAD/studio.toml" --dry-run=client -o yaml | kubectl -n reva-studio apply -f -
   kubectl -n reva-studio rollout restart deployment studio-server
   kubectl -n reva-studio rollout status deployment studio-server
   ```

   This restarts `studio-server`. The host creates missing accounts at start.
4. As an admin, create two test cohorts (`Load test A`, `Load test B`) on the People page and import the first 100 and the next 100 rows of `$LOAD/students/roster.csv` into them (the page calls `POST /api/people/cohorts/{cohort}/roster`). Make the generated teachers faculty of those cohorts.
5. Publish one small test lab per cohort (CPU notebook, one GPU experiment) and note the lab id, version and cohort id. Do not use a real course lab.

Undo after the tests, inside the same quiet window (each step restarts `studio-server`):

1. Disable the test accounts on the People page.
2. Put the saved ConfigMap back and restart:

   ```bash
   kubectl -n reva-studio replace -f "$LOAD/studio-config.backup.yaml"
   ```

3. Remove exactly what the patch added. Find the two entries by name, and let the `test` operations refuse the patch if the index does not point at them:

   ```bash
   v=$(kubectl -n reva-studio get deployment studio-server -o json | jq '.spec.template.spec.volumes | map(.name) | index("load-accounts")')
   m=$(kubectl -n reva-studio get deployment studio-server -o json | jq '.spec.template.spec.containers[0].volumeMounts | map(.name) | index("load-accounts")')
   echo "volume index $v, mount index $m"   # both must be numbers, not null
   kubectl -n reva-studio patch deployment studio-server --type json -p "[
     {\"op\":\"test\",\"path\":\"/spec/template/spec/containers/0/volumeMounts/$m/name\",\"value\":\"load-accounts\"},
     {\"op\":\"remove\",\"path\":\"/spec/template/spec/containers/0/volumeMounts/$m\"},
     {\"op\":\"test\",\"path\":\"/spec/template/spec/volumes/$v/name\",\"value\":\"load-accounts\"},
     {\"op\":\"remove\",\"path\":\"/spec/template/spec/volumes/$v\"}]"
   kubectl -n reva-studio rollout status deployment studio-server
   ```

   If nothing else changed the deployment since the patch, `kubectl -n reva-studio rollout undo deployment studio-server` does the same; check `kubectl -n reva-studio rollout history deployment studio-server` first.
4. `kubectl -n reva-studio delete secret studio-load-accounts`.
5. `shred -u` the files in `$LOAD`, including the ConfigMap backup.

### 0.4 Fill in the drill files

Copy each scenario to `$LOAD` and replace every `REPLACE-WITH-...` value:

```bash
cp tools/load/scenarios/{lab-day-2x100,ai-crowd-500,booking-storm}.toml "$LOAD/"
```

- Times are RFC 3339 in UTC, for example `2027-01-11T09:00:00Z`. A lab start must be far enough ahead for the planner to accept it.
- `experiment_id` names an experiment (with AI help on) of the test lab that the load cohorts can open. Students may only use the notebook AI inside an experiment; without it the host answers `403 ai_off`, which is correct, not a load failure. For the AI crowd, assign the test lab to both cohorts so all 500 accounts can open it (the 300 accounts outside the two cohorts need a third test cohort with the same lab).
- `max_confirmed_at_once` in `booking-storm.toml` is the number of practice seats: `lab_gpus × shares_per_lab_gpu` from `GET /api/planner/settings` (Settings, Planner, as an admin).

## 1. Two labs of 100 students at once

Covers sign-in, open lab, notebook start on CPU, autosave every minute, GPU turn rotation from the planner, and check-my-work.

```bash
target/release/studio-load lab-day "$LOAD/lab-day-2x100.toml" "$LOAD/students/accounts.toml" "$LOAD/staff/accounts.toml"
```

What it does:

1. One teacher per lab books it with `POST /api/planner/labs`, then reads every reservation's turns with `GET /api/planner/reservations/{id}/turns`.
2. 200 students arrive over `ramp_seconds`. Each signs in, opens the lab (`GET /api/notebooks/labs/{lab}`), starts it on the CPU server (`POST .../start` with `runtime = "cpu_server"`), autosaves (`POST .../versions`) every `autosave_every_seconds`, presses check-my-work (`POST /api/chat/notebook-ai/ask` with `action = "check"`) every `check_every_seconds`, waiting out `busy` replies, and stops the notebook at the end.
3. The teachers read the turns again, then cancel the bookings.

Pass when:

| Measure | Threshold |
|---|---|
| Success of every flow | at least 99 % |
| p95 sign-in, lab open | 5 s |
| p95 notebook start on CPU | 60 s |
| p95 autosave | 3 s |
| p95 check-my-work (including queue) | 30 s |
| p95 planner lab booking | 10 s |
| GPU turns planned | above 0 |
| GPU turns read back at the end | above 0 (a turn list the tool cannot read fails the read flow) |
| Turns that double-book a share or a person (including one person on two shares in the same booking), at the start and at the end | 0 |
| Reservations left uncancelled | 0 |

While it runs, watch CPU and memory of the notebook nodes and the queue depth on the admin monitoring page; note them with the report.

## 2. 500 concurrent AI users

```bash
target/release/studio-load ai-crowd "$LOAD/ai-crowd-500.toml" "$LOAD/students/accounts.toml"
```

Each of 500 users signs in and, every `think_seconds` for `rounds` rounds, asks the notebook AI (`POST /api/chat/notebook-ai/ask`, rotating `explain`, `hint`, `check`, `fix_error`) and then a streamed chat question (`POST /api/chat/completions`). A `busy` reply records its queue `position` and is retried every `busy_retry_seconds` up to `max_queue_wait_seconds`.

The report lists p50, p95 and p99 per flow and the queue positions seen (`queue_busy_replies`, `queue_position_p50`, `queue_position_p95`, `queue_position_max`).

| Measure | Threshold |
|---|---|
| Success of every flow | at least 95 % |
| p95 sign-in | 5 s |
| p95 notebook AI answer, including time queued | 60 s |
| p95 chat answer to the end | 30 s |
| p95 chat time to first token | 10 s |
| p95 queue position | at most 250 |

## 3. Planner booking storm

```bash
target/release/studio-load booking-storm "$LOAD/booking-storm.toml" "$LOAD/students/accounts.toml" "$LOAD/staff/accounts.toml"
```

300 students each send two practice requests for the same hour (`POST /api/planner/requests`) within `ramp_seconds`, while teachers send 50 lab previews (`POST /api/planner/preview`) for the same time. A teacher reads the calendar before and after (`GET /api/planner/calendar`) and every live booking's turns.

| Measure | Threshold |
|---|---|
| Success of every flow (a `409 calendar_conflict` or `409 practice_limit` refusal counts as correct) | 100 % |
| Refusals with any other status or code | 0 |
| Turns that double-book a GPU share or a person | 0 |
| Practice bookings that overlap for one person | 0 |
| Accepted bookings missing from the calendar read-back | 0 |
| Lab bookings created by previews | 0 |
| Practice bookings confirmed at the same time | at most `max_confirmed_at_once` |
| p95 practice request, calendar read | 5 s |
| p95 lab preview | 10 s |

## 4. GPU server failure drill

Needs the cluster and an agreed maintenance window. It takes `worker-2` (the student GPU node, RUNBOOK section 9.1) out of service and checks that the studio degrades and recovers as designed. Only the cordon and drain change anything; the watch script is read-only.

1. Before: record `kubectl get node worker-2 -o jsonpath='{.status.allocatable}'`, `kubectl get pods -A -o wide --field-selector spec.nodeName=worker-2`, and the GPU allocation page. Start the watch in a second terminal:

   ```bash
   tools/load/watch-host.sh https://aistudio.reva.edu.in 1800 "$LOAD/gpu-drill.csv" reva-studio
   ```

2. Confirm no real work is on the node: the pod list from step 1 must show only the model routers, system daemons and drill pods, no student notebook, GPU booking session or fine-tune run of a real person, and the planner calendar must have no real booking for the next hour. If there is any, stop and pick another window.
3. Start a short AI crowd (`users = 50`, `rounds = 10`) so there is traffic.
4. `kubectl cordon worker-2`, then `kubectl drain worker-2 --ignore-daemonsets --delete-emptydir-data --timeout=300s`. Note the time. `--delete-emptydir-data` deletes every `emptyDir` volume of the evicted pods for good: anything a pod kept only there is lost. That is why step 2 must find no real work.
5. Observe for 10 minutes, then `kubectl uncordon worker-2`. Note the time.
6. After: wait for the router pods in `reva-inference` to be `Running` and repeat the before checks.

| Check | Pass |
|---|---|
| `studio-server` `/readyz` during the drain (watch log) | 200 on every sample: the web app does not depend on the GPU node |
| AI requests during the outage | answered by the other tier or refused with a clear `busy` or problem reply; no 5xx in the crowd report |
| Admin monitoring and GPU allocation pages | show `worker-2` as unavailable within 2 minutes of the drain |
| Planner | read the turns of the next lab back: no new turn is placed on a `worker-2` share while it is cordoned |
| Recovery | router pods `Running` and an AI answer served from `worker-2` within 15 minutes of uncordon |
| Data | no notebook version lost: the autosave count before and after matches for the drill accounts |

If a check fails, follow RUNBOOK section 2.1 (model router down) and record what was seen.

## 5. Backup restore drill

Needs the cluster. Follows the steps in `deploy/k8s/README.md` ("Move from the old host", step 3) and RUNBOOK sections 3 to 5, but into a scratch database so live data is never touched.

1. Check the nightly job (read-only):

   ```bash
   kubectl -n reva-studio get cronjob studio-backup
   kubectl -n reva-studio get jobs -l app=studio-backup --sort-by=.status.startTime
   ```

2. Take one now: `kubectl -n reva-studio create job --from=cronjob/studio-backup studio-backup-drill`, and wait for it to complete. Note the archive name from its log (`kubectl -n reva-studio logs job/studio-backup-drill`).
3. Create an empty scratch database `reva_studio_drill` on the cluster Postgres.
4. Start a pod labelled `app: studio-restore` from the studio image with `studio-data` mounted read-only and an empty scratch directory. In the pod, write the drill database URL into a variable, print the database name it points at, and go on only if it says `reva_studio_drill`:

   ```bash
   DRILL_URL="$(sed 's#/[^/?]*\([?].*\)\{0,1\}$#/reva_studio_drill\1#' /var/run/reva-studio/database_url)"
   echo "$DRILL_URL" | sed 's#.*/\([^/?]*\).*#target database: \1#'
   read -r -p "Type reva_studio_drill to continue: " answer && [ "$answer" = reva_studio_drill ]
   ```

   `studio-backup restore` also refuses a database that has tables, but never point it at the live database name. Then run `studio-backup restore` with `--database-url "$DRILL_URL"` and `--blobs` at the scratch directory, then `studio-backup verify`. Time both.
5. Start a second `studio-server` against the scratch copy, as RUNBOOK section 5 does with `restore-rehearsal.sh` (other ports, no `[notifications]`), port-forward to it, sign in with a generated teacher account, and open a lab and the calendar.
6. Drop `reva_studio_drill`, delete the scratch pod and directory.

| Check | Pass |
|---|---|
| Last nightly job | `Complete` within the last 26 hours |
| Drill backup job | `Complete`, archive present |
| `studio-backup restore` | prints its success line, exit 0, no row-count or checksum mismatch |
| `studio-backup verify` | exit 0 |
| Restore time (restore plus verify) | recorded; under 30 minutes |
| Scratch server `/readyz` | 200 within 60 s |
| Sign in and read a lab and the calendar | work; the drill accounts and their bookings from earlier drills are present |
| Live system | untouched: `/readyz` on `aistudio.reva.edu.in` 200 throughout |

## 6. Agentic ramp on the model endpoint

This run answers one question: how many people doing long agentic tasks at the same moment can one GPU carry? It talks straight to the model's OpenAI-compatible endpoint (`POST {base_url}/chat/completions`, streaming, bearer token), so it measures the model and its router, not Studio's web chat. It needs no Studio accounts, changes no configuration and restarts nothing. Sections 0.2 to 0.4 are not needed for it.

It does load the model that real users share. With the default steps it holds up to 400 requests open at once against a server that works on 128 at a time, so for about half an hour everyone else's answers are slow or refused. Run it only in a quiet window, tell the lab staff, and stop it with Ctrl-C if a real class turns up. Stopping it drops its open requests and writes no report.

### What one simulated user does

Each simulated user runs one session after another. A session is one agentic task:

1. It sends a system message, a task and three tool definitions (`read_file`, `search_code`, `run_command`).
2. Every turn sends the whole conversation so far again. When the model answers with a tool call, the tool replies with made-up text of about `tool_result_tokens` tokens (one result for each call), so the context keeps growing. When the model answers with text, the user sends a short "go on" message.
3. The session ends after `turns` turns, or earlier once the last request's prompt and answer together pass `max_context_tokens`. A session whose request fails ends there, and that user waits `failure_pause_seconds` before starting the next.

The task and every tool result differ between sessions, so the server cannot answer one session from another's cache. Inside one session the conversation repeats from turn to turn, as it does for a real agent.

The ramp holds each number in `steps` for `step_seconds`. Each step adds users, spread over `ramp_seconds`, on top of the ones already running, and every user starts a new session as soon as the last one ends. After each step the tool checks two limits. If the step's success rate is below `min_success_percent`, or its p95 time to first token is above `max_first_token_p95_seconds`, the ramp stops there and the later steps do not run.

### Run it

1. Put the endpoint's token in a file of its own, readable only by you. Type or paste it in an editor; never put it on a command line or in the scenario file:

   ```bash
   install -m 600 /dev/null "$LOAD/model-token"
   ```

   ```bash
   "${EDITOR:-nano}" "$LOAD/model-token"
   ```

2. Copy the scenario and set `base_url` (the endpoint's address ending in `/v1`) and `model` (the name the endpoint serves the model under):

   ```bash
   cp tools/load/scenarios/agentic-ramp.toml "$LOAD/"
   ```

3. From a machine on the VPN, with the Grafana GPU and vLLM panels open beside it:

   ```bash
   target/release/studio-load agentic-ramp "$LOAD/agentic-ramp.toml" "$LOAD/model-token"
   ```

   The tool first sends one request. If that fails (wrong address, model name or token), it says why and nothing else runs. Otherwise it prints one line as each step ends and the full table at the end. The default ramp takes 25 minutes when every step holds.

4. `shred -u "$LOAD/model-token"` when the runs are done.

To measure with the model's thinking left on, set `enable_thinking = true`. By default every request carries `chat_template_kwargs: {"enable_thinking": false}`. Run both and keep both reports; thinking adds output tokens to every turn.

### Scenario file

| Key | Default | Meaning |
|---|---|---|
| `base_url` | none | Endpoint address ending in `/v1` |
| `model` | none | Model name sent in each request |
| `report` | none | Path for the JSON report |
| `steps` | `[25, 50, 100, 200, 400]` | Simultaneous sessions held in each step; must rise |
| `step_seconds` | 300 | How long each step is held |
| `ramp_seconds` | 10 | The users a step adds start spread over this long |
| `turns` | 20 | Requests in one session |
| `tool_result_tokens` | 1500 | Size of each made-up tool result, in words of about one token each |
| `max_context_tokens` | 60000 | A session ends once prompt plus answer pass this |
| `max_output_tokens` | 400 | `max_tokens` of each request |
| `enable_thinking` | `false` | `false` sends `enable_thinking: false`; `true` leaves the model's own setting |
| `request_timeout_seconds` | 300 | A request with no complete answer by then counts as `timeout` |
| `failure_pause_seconds` | 1 | Wait after a failed session before that user starts another |
| `min_success_percent` | 90 | A step below this stops the ramp |
| `max_first_token_p95_seconds` | 30 | A step above this stops the ramp |

### Read the result

One row per step:

| Column | JSON field in `steps[]` | Meaning |
|---|---|---|
| step | `concurrency` | Simultaneous sessions held |
| started, finished | `sessions_started`, `sessions_finished` | Sessions begun in the step, and sessions that reached the turn limit or the context ceiling in it. `sessions_failed` counts those ended by an error |
| requests, success | `requests`, `succeeded`, `success_percent` | Requests that ended in the step and the share answered completely |
| first p50, first p95 | `first_token_p50_seconds`, `first_token_p95_seconds` | Time to the first streamed token (text, reasoning or tool call): the wait a user sees, queueing included |
| answer p50, answer p95 | `answer_p50_seconds`, `answer_p95_seconds` | Time to the end of the answer |
| tok/s each | `output_tokens_per_second_per_request_p50` | Median writing speed of one answer, counted from its first token to its end |
| tok/s all | `output_tokens_per_second_total` | Output tokens of the whole step divided by the step's length: what the GPU delivered |
| prompt p50, prompt p95 | `prompt_tokens_p50`, `prompt_tokens_p95` | Prompt tokens per request, as the endpoint counted them |

Under a row, each error kind has a line with its count (`errors` in the JSON): `http 429`, `http 503` and other statuses, `timeout`, `context length` (the endpoint refused the prompt as too long), `unreachable`, `stream error` (the answer broke off) and `empty answer`. A note quotes the first message of each kind. `tool_call_answers` in the JSON says how many answers were tool calls; if it is far below `succeeded`, the model mostly answered in text and the contexts grew more slowly than planned, which the prompt columns will show.

The lines below the table give the verdict:

- `last good step: N concurrent sessions` (`measures.last_good_concurrency` in the JSON) is the highest step that kept both limits. That is the capacity figure for this workload.
- `the ramp stopped at N concurrent sessions; steps not run: ...` appears when a step broke a limit. The `FAIL` line names which limit. The tool then exits with status 1; that is a finding, not a broken run.

How to judge the steps:

- While `tok/s all` still rises from step to step, the GPU has room. When it flattens while `first p95` climbs, added users only wait in the queue: the GPU is full at about that step.
- vLLM works on 128 requests at a time. The steps of 200 and 400 go past that on purpose, to show what users see when requests queue or are refused. Compare their `first p95` and error lines with the Grafana panels for running and waiting requests.
- A falling `tok/s each` with a steady `first p95` means answers are written more slowly but still start promptly.
- Requests are counted in the step in which they end, and requests still open when the ramp ends are dropped and not counted.
- If a note says the token counts are estimates, the endpoint sent no usage figures; treat the token columns as rough.

A concurrent session here is a user in the middle of a task with no pause between turns. The number of people one GPU can carry is the last good step divided by the share of users who are mid-task at the same moment. That share has to come from real usage figures; this tool does not measure it. For 1,000 users on one GPU the last good step must be at least 1,000 times that share.

Record with the report: the model name, the vLLM settings (context length, maximum simultaneous requests), the GPU memory and the running and waiting request counts seen during each step, and whether thinking was on.

## Results

Fill this in from the JSON reports in `target/load/` and the drill notes.

| Scenario | Command | Status | Date | Result |
|---|---|---|---|---|
| Two labs of 100 | `studio-load lab-day` | needs cluster | | |
| 500 AI users | `studio-load ai-crowd` | needs cluster | | |
| Booking storm | `studio-load booking-storm` | needs cluster | | |
| GPU server failure | section 4 | needs cluster | | |
| Backup restore | section 5 | needs cluster | | |
| Agentic ramp, thinking off | `studio-load agentic-ramp` | needs cluster | | |
| Agentic ramp, thinking on | `studio-load agentic-ramp` | needs cluster | | |

## Seen on a fake host while building the drills

These are not cluster results. On a local debug build with every adapter faked and a pool of 20 database connections, a storm of 40 requesters sending 80 practice requests at once got 27 answers of `500 planner_failed`, with the log saying `pool timed out while waiting for an open connection` behind `pg_advisory_xact_lock(hashtext('planner_calendar'))`, and a p95 of 20 s. Every planner write waits on one calendar-wide lock while holding a connection. The booking storm on the cluster will show whether the real pool size and a release build hide this; if it reports `500` refusals, this is the first place to look. CI runs a smaller storm of 15 requesters so the gate stays green while it checks the refusal and double-booking rules.

## What runs in CI

The "Load test against fakes" job runs the classes of 60 and 300, `fake-ai-crowd-60.toml` and `fake-booking-storm.toml` against a host with every adapter faked (`FAKE_STAFF=60 FAKE_PLUGINS=chat,labs,planner tools/load/fake-host.sh 300 ...`). The fake AI crowd signs in as the 60 generated teachers, because there is no published lab on the fake host and students get notebook AI only inside an experiment. Times in the fake booking storm are written `+75h`: hours from the start of the current hour, so the file never goes stale; the cluster files may use the same form. That proves the tool and the routes, not the cluster's capacity. The lab day needs a published lab, a notebook runtime and the planner's GPU directory, and the drills in sections 4 and 5 need the cluster, so those run only in the tool's tests against an in-process fake (`tools/load/tests/drills.rs`). The agentic ramp also runs only in the tool's tests (`tools/load/tests/agentic.rs`), against an in-process fake of `/v1/chat/completions` that answers with tool calls and text; the fake host has no such endpoint.

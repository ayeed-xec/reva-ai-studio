# AI Studio production plan

Integration branch: `production-v1`, cut from `origin/cluster-full-studio` (PR 144, stacked on PR 143 `sso-keep-admin-passwords`).
Each package is one PR against `production-v1`. The last PR goes from `production-v1` to `main` and stays unmerged: the user releases it in one step.

## Resume here

1. Read the status table below. Every package names its branch and PR.
2. A package is merged only when CI is green on its last commit, a reviewer that did not write it found no open correctness or security problem, and its new behaviour has tests.
3. Work that needs the real cluster is marked "needs cluster" and is never claimed as tested.

## Status

| Package | Branch | PR | State | Evidence |
|---|---|---|---|---|
| A. Shared design: schema and contracts | `pkg/a-shared-design` | ayeed-xec/reva-ai-studio#145 | merged | CI green on cfe3d7d (all 9 jobs); 13 capacity and property tests, 6 database tests; reviewer found 2 blocking gaps (confirmed lab removable by decline, delete or kind change; block confirmable over booked turns), both fixed with tests |
| B. Clean-up: menus, removals, wording, mentor details | `pkg/b-cleanup` | ayeed-xec/reva-ai-studio#148 | merged | CI green on 52c7494 (all 9 jobs); menus.test.tsx per-role menus, staff_details.rs permissions, researcher-phase host test, ships_no_retired_page; reviewer: nothing blocking. Follow-ups noted: audit-log admin edits of mentor details, single-user lookup |
| C. One calendar and planner | `pkg/c-planner` | ayeed-xec/reva-ai-studio#147 | merged | CI green on 1ef46b0 (all 9 jobs); 17 Postgres service tests incl. worked example (4 groups of 45 min, one turn each), overlap, blocks, confirmed lab never displaced, 85% boundary, practice and personal quotas, horizon and open-request cap, mentor books only taught batches, privacy of calendar and turns, cancel-then-approve refused, concurrent requests; planner property test with real busy students and blocks; HTTP permission tests; 5 web tests. Reviewer found students could auto-book unlimited catch-up and personal time, plus privacy and race gaps; all fixed with tests. No GPUs seeded: needs cluster node names |
| D. Lab builder: experiments, trial run, semester timetable | `pkg/d-lab-builder` | ayeed-xec/reva-ai-studio#149 | merged | CI green on 57575ee (all 9 jobs); 10 builder tests (tests/teams/builder.rs) incl. students never get solution/checks, non-author copy carries no solution/checks, correction keeps a graded submission; 7 web tests. Reviewer found a private-solution leak through copy; fixed with test. Real GPU memory in trial: needs cluster |
| E. CPU and GPU notebooks | `pkg/e-notebooks` | ayeed-xec/reva-ai-studio#152 | merged | CI green on d1544be (all 9 jobs); seat state unit and property tests; Postgres tests: missed turn reassigned whole, disconnect hold, give back, GPU ends with the lab, present multi-slot student keeps all slots; notebooks: no seat no GPU, GPU reaped server-side when the student stops polling (turn end, seat given away), memory-kill message; notebook AI bound to the lab named in the request; student with no batch can ask to join. Reviewer found multi-slot slots lost at minute 5 and no server-side GPU stop; both fixed with tests. Real GPU switching, memory and time limits, notebooks.aistudio.reva.edu.in DNS: needs cluster |
| F. AI in the notebook | `pkg/f-notebook-ai` | ayeed-xec/reva-ai-studio#146 | merged | CI green on e90ce99 (all 9 jobs); host tests in crates/studio-server/tests/host/notebook_ai.rs: marker planted in solution and checks never reaches the model, full/hints/off enforced, students without an experiment get off, accepted suggestions counted by the server, mentor-only usage, answer cap; 9 web tests. Reviewer found a help-level bypass (omitted experiment id); fixed with tests. Open: a student can name another full-help experiment of their own batch until notebooks carry their experiment (package E) |
| G. Live class, attendance, practice | `pkg/g-live-class` | [155](https://github.com/ayeed-xec/reva-ai-studio/pull/155) | merged | 10/10 CI green on ff06ff1; review found 2 blockers (student could hold two seats via spare/extend; activity window counted to lab end and after class) fixed with tests, re-review APPROVE. Shortcuts: confirmed attendance not in weekly report; stuck thresholds fixed (10 min, 3 failing runs); spare uses only the lab's shares |
| H. Reports and emails | `pkg/h-reports` | ayeed-xec/reva-ai-studio#150 | merged | CI green on 0d19f42 (all 9 jobs); xlsx read back with calamine, PDF parsed with lopdf, mentor scope refused for other batches, weekly mail re-checks live permissions (demoted admin, pseudonyms, disabled), decisions mailed or put in the in-app inbox without SMTP (incl. declined practice request), disabled account: lab token and gateway key refused before clean-up, durable clean-up jobs. Reviewer found a report-mail permission leak, non-durable disable and missing decision wiring; all fixed with tests. Real SMTP and hub stop: needs cluster |
| I1. Proof: cluster load-test scripts | `pkg/i1-load` | ayeed-xec/reva-ai-studio#151 | merged | CI green on 5d54707 (all 9 jobs, incl. fake AI crowd and fake booking storm); 31 unit and 7 in-process drill tests incl. cleanup after a refused second lab; reviewer's operator-safety points fixed (cleanup on every exit, exact patch undo, live config backup, drain and restore guards). Every cluster result: needs cluster (docs/load-tests-on-cluster.md) |
| C2. Planner under load | `pkg/c2-planner-load-fix` | ayeed-xec/reva-ai-studio#153 | merged | CI green on 1031fab (all 9 jobs); tests/load.rs: 80 concurrent requests on a 5-connection pool with no internal errors (about 1.5 s locally), weekly limit under concurrency, confirmed lab keeps seats while practice races, block committed while waiting is honoured, approve after cancel is 409. Cause: the calendar lock was held while borrowing a second pooled connection. Busy now answers 503 calendar_busy |
| I2. Proof: end-to-end journeys | `pkg/i2-journeys` | [154](https://github.com/ayeed-xec/reva-ai-studio/pull/154) | merged 3286090 | 10/10 CI jobs green on 6c74960; 23 of 24 journeys pass with generated accounts (Home next-turn card skipped, not built); review: nothing blocking, follow-ups (strict route asserts, sign-in browser cleanup, time-dependent seat test) go to I3 after G |
| I3. Proof: journeys hardening and live class journey | `pkg/i3-journeys` | [157](https://github.com/ayeed-xec/reva-ai-studio/pull/157) | merged | 10/10 CI green on a99ee1b; local 24 pass, 0 fail, 0 skip, 1 todo (Home next-turn card not built); review: no blockers (follow-ups: run.sh trap may kill an old pid when host.sh refuses a non-empty directory; assert before notified.phase) |
| J. Planner admin settings (GPUs, shares, planning settings, approval switches) | `pkg/j-planner-admin` | [156](https://github.com/ayeed-xec/reva-ai-studio/pull/156) | merged | 10/10 CI green on 64723e0 (after update with production-v1); review found check-then-write race and silent stranding by role/memory change, fixed with tests, re-review: no blockers. Shortcuts: settings read via pool under the lock; stranded-by-override turns not auto-notified; role-only change does not re-check share fit; override reason via browser prompt (K replaces) |
| K. Polished UI and components | `pkg/k-ui-polish` | [158](https://github.com/ayeed-xec/reva-ai-studio/pull/158) | merged | 10/10 CI green on 910cf5e; 817 web tests, 24 e2e journeys; review: no blockers; before/after screenshots in docs/ui |
| K2. UI polish, second pass | `pkg/k2-ui-polish` | [159](https://github.com/ayeed-xec/reva-ai-studio/pull/159) | merged | 10/10 CI green on f097b9b; 830 web tests, 24 e2e journeys; review found 2 issues (student hero called grades without the right; Tab in menu lost focus) fixed with tests, re-review approve |
| L. Confirm the four defaults | `pkg/l-confirm-defaults` | [161](https://github.com/ayeed-xec/reva-ai-studio/pull/161) | merged | 10/10 CI green on 8529c88; review: no blockers; user chose "Keep all four defaults" on 2026-12-16; the settings page shows them as confirmed lab policy |
| M. Home next GPU turn card, 60-student labs | `pkg/m-next-turn` | [162](https://github.com/ayeed-xec/reva-ai-studio/pull/162) | merged | 10/10 CI green on 730debb; own-turn-only endpoint tests, 60-student capacity and DB tests, e2e journeys now with 60 students (25/25); review approve. Follow-ups: card uses Asia/Kolkata, multi-slot seat label shows first slot |
| N. Per-lab plan overrides by admin (students per share, groups or turn length, changeover, seat cap) | `pkg/n-lab-plan` | [165](https://github.com/ayeed-xec/reva-ai-studio/pull/165) | merged | 10/10 CI green on a58da2f; 11 lab_plan Postgres tests incl. notified/active turns never re-planned and in-lock clock; review found a start-time race (fixed), re-review: no blockers. Follow-ups to Q: authorize before taking the calendar lock; cancelled-lab message; second pool connection while the lock is held |
| M2. Turn card: one studio time zone, multi-slot seat label | `pkg/m2-turn-card-fixes` | [163](https://github.com/ayeed-xec/reva-ai-studio/pull/163) | merged | 10/10 CI green on 0f651a4; 2-slot Postgres test, Tomorrow-by-calendar-day and IST label web tests; review: no blockers. Follow-ups to Q: IST label check should probe at the turn's start; server SQL still names Asia/Kolkata directly |
| O. Automatic attendance, attendance in weekly report, audit of staff-detail edits, mentor analytics dashboard | `pkg/o-attendance-analytics` | [166](https://github.com/ayeed-xec/reva-ai-studio/pull/166) | merged | 10/10 CI green on f936363; security review found names shown to management and stale batch scope in reports (both fixed with tests), re-review: no blockers. Shortcuts: management sees no student rows; labs before 0082 get no automatic marks; completed = submitted |
| P. Release clean-ups: shared error states on older pages, e2e runner PID safety, Cargo.lock, gateway timing test measurement | `pkg/p-cleanups` | [164](https://github.com/ayeed-xec/reva-ai-studio/pull/164) | merged | 10/10 CI green on 4d3418b; gateway latency test now in its own binary (cause of the one-off failure: contention from 95 parallel DB tests, 40 samples), 20 warm-ups, 200 samples, same 20 ms bar; review: not weakened. Cargo.lock already correct. Follow-up: Home KPI row hides stale figures on a failed refetch |
| Q. Planner and attendance follow-ups | `pkg/q-followups` | [167](https://github.com/ayeed-xec/reva-ai-studio/pull/167) | merged (8750297) | 10/10 CI on 56351bf; independent review: no blockers, two findings fixed with tests (untouched save never reverts a correction made meanwhile; a failed attempt record does not stop the job); migration 0083 additive; e2e 26/26 locally |
| R. GPU inventory from the cluster | `pkg/r-gpu-inventory` | [169](https://github.com/ayeed-xec/reva-ai-studio/pull/169) | merged (00ad399) | 10/10 CI on fc236b8; security review: no blockers, three notes fixed with tests (no redirects with the token, partial apply still audits and notifies, unassigned to a role makes shares); migration 0084 additive; real cluster and Rancher check: needs cluster |
| S. Per-student and bulk attendance confirmation | `pkg/s-attendance-confirm` | [168](https://github.com/ayeed-xec/reva-ai-studio/pull/168) | merged | 10/10 CI on 50d853d; review: no blockers, four notes fixed with tests (one admin access rule, stale rows kept, cancelled labs and final rows refused, bounds and lab-level confirmation) |
| Final: production-v1 into main | `production-v1` | [160](https://github.com/ayeed-xec/reva-ai-studio/pull/160) | open, left unmerged for the user | 10/10 CI jobs green on 169f6c6 (incl. End-to-end journeys); mergeable; release goes live in one step; the user merges |
| aiDAPTIV+ | none | none | waits on the vendor | left out by instruction |
| Memory limits per student, 2 labs of 100 at once, 500 AI users, GPU server failure, backup restore | none | none | needs cluster | no cluster access in the build session |

## The plan

### Starting point

* Integration branch `production-v1` from `origin/cluster-full-studio`. Not from `main`: it lacks PRs 143 and 144.
* Push early and often.
* Extend what exists (labs, batches, bookings, grading, notebooks, the Ask AI panel, live class, reports, queue); do not rebuild it.

### Rules

* Decide from evidence (code, tests, CI, this brief) and record each decision below.
* One PR per package against `production-v1`, merged when CI is green on the final commit, a separate reviewer finds no unresolved correctness or security problem, and the new behaviour has tests. Never skip, weaken or delete a test.
* No deploying, image release tags, cluster, server or VPN access.
* No secrets, no real student data; generated test accounts only.
* No code comments; deliberate shortcuts go in the PR description.
* Migrations are additive. Removing a screen hides the UI and its route; stored data stays.

### Packages and order

* A. Shared design first, before any fan-out: schema and API contracts for experiments, reservations, groups and turns, seats and approval rules.
* B. Clean-up: role menus, removals, plain wording, mentor details (employee ID, department, phone).
* C. One calendar and planner (needs A).
* D. Lab builder (needs A): experiments, trial run, semester timetable.
* E. CPU and GPU notebooks (needs C).
* F. AI in the notebook (after A, alongside).
* G. Live class and attendance, practice requests (needs C, E).
* H. Reports and emails (alongside).
* I. Proof: end-to-end journeys for Admin, Mentor and Student with generated accounts, planner property tests, load-test scripts ready for the cluster.
* aiDAPTIV+ is left out: it waits on the vendor.

### Roles

One address for everything including notebooks: `aistudio.reva.edu.in`. Nothing depends on the old rivo host.

* Student: Home (today's lab and next turn), My labs, My notebooks, My grades, Practice requests, AI chat, My account.
* Mentor: Home, My batches, My labs (with library), Timetable and booking, Live class, Grading, Reports, My account.
* Admin: Overview, Approvals, GPU calendar, People and batches, AI models, Reports, Settings, Audit log. Under Advanced: Cluster console, Role permissions, Connections, Features.
* Remove: Add-ons, Manage add-ons, What's new, Endorse GPU hours, the old GPU-hours request page.
* Merge: Batch usage, Token usage and Insights into Reports. Token budgets, Class model limits, Limits, Notification messages and Sent notifications into Settings. Student notebooks into My batches.
* Hide from students and mentors: Access keys, Available models, My usage, Datasets, Fine-tune.
* Hide until the researcher phase: Book a GPU, Training jobs, Training queue, My models, Kaggle, OneDrive.

### Calendar and planner

* A lab holds several experiments, each CPU or GPU, with minutes, dataset and marks. The planner rotates groups through the GPU while others do CPU work.
* GPU roles are settings: 2 GPUs for student labs, 1 research, 1 AI answers. The two lab GPUs are 8 shares of 24 GB: 32 seats at 4 students a share, 16 at 2, 8 at 1. Measured memory from the trial run decides which.
* Approve automatically when GPU minutes needed are at most 85% of what the booked time offers; otherwise offer other times, a longer lab, smaller groups, or ask the admin. Each role has an automatic or manual switch.
* Labs, practice and personal requests share one calendar. The database prevents double booking. Two batches may overlap if the minutes fit. A confirmed lab is never cancelled to fit another.
* Priority: confirmed labs, catch-up, practice, personal use.
* Admin can block time and override a full day; the audit log records who and why.
* Worked example: 100 students, 3 hours, one GPU experiment, 32 seats gives 4 groups of about 45 minutes before changeover.

### Mentor journeys

* Create a lab from blank, the library or an earlier lab. Per experiment: aim, instructions or pseudocode, required function and result names, CPU or GPU, minutes, dataset, marks, AI help level. Private solution and checks; AI may draft both for review.
* Trial run executes the solution and measures time and GPU memory; the planner uses them plus a margin. Warn before booking when memory is too high. Then publish.
* Book one date or a semester timetable; see groups, turns and GPU minutes per student before confirming.
* Live class shows each student: not joined, on CPU, on GPU, waiting, stuck, finished. Mentor views a notebook read-only, messages, swaps turns, gives spare minutes, extends if free. Another mentor of the batch can run the class.
* Attendance and completion come from real activity; the mentor corrects and confirms. Review automatic marks, comment, release grades.
* Cancelling frees seats and tells students. Corrections after publishing keep student work and show what changed.

### Student journeys

* Instructions left, notebook middle, AI right. The notebook starts empty with one headed section per experiment.
* CPU experiments run straight away. Notice 5 minutes before a GPU turn; the same notebook switches to GPU with files kept and variables cleared, and returns to CPU at the end. Save every minute.
* Missed turn: the seat goes to someone waiting after 5 minutes. Disconnect: seat held 5 minutes. Finished early: give the seat back. Late: later turn or spare seat.
* Too much GPU memory or endless code affects only that student, with a clear message. No seat, no start.
* "Check my work" any number of times, then submit; later see marks, comments and failed checks.
* GPU access ends with the lab. Work stays editable on CPU until the due date. More GPU time needs a practice request.
* A student in no batch sees that on Home and can ask to be added.

### AI in the notebook

* Five actions: Explain, Hint, Write code, Check, Fix error. Proposed code is a suggestion to accept or reject; nothing runs by itself.
* It sees instructions, the student's code and the last error. It never receives the mentor's solution or hidden checks; enforced and tested on the server.
* Help level per experiment: full, hints and explanations only, or off. Enforced on the server.
* Mark AI-written cells, show the mentor how much was AI-written, allow two or three short understanding questions.
* Use whichever model is configured; never choose, install or hard-code one. When busy, show the place in the queue.

### Sign-in, reports, emails

* Microsoft Entra SSO for everyone except named password accounts and the emergency administrator (PR 143). Disabling an account ends access at once and keeps the work.
* Weekly Excel and PDF reports. Emails for every decision over configurable SMTP; with none configured, the message shows in the app and nothing fails.

### Defaults confirmed by the user on 2026-12-16 (all settings, kept as they were)

| Setting | Default | Where |
|---|---|---|
| Labs may borrow the research GPU when nobody booked it | off | `PlannerSettings::labs_borrow_research_gpu` |
| AI help | full help, AI cells marked | `PlannerSettings::ai_help_default`, `mark_ai_cells` |
| Notebooks editable on CPU until the due date | on | `PlannerSettings::editable_on_cpu_until_due` |
| Practice per student per week | 60 minutes | `PlannerSettings::practice_minutes_per_week` |

## Package A design

### Schema (`crates/studio-db/migrations/0069_planner.up.sql`, additive)

| Table | Holds |
|---|---|
| `labs_experiments` | experiments of one lab version: aim, instructions, required names, device (`cpu`/`gpu`), minutes, dataset, marks, AI help (`full`/`hints`/`off`), private solution and checks blob keys, trial-run measurement (seconds, GPU memory) |
| `planner_gpus` | each physical GPU and its role (`student_lab`, `research`, `ai_answers`) |
| `planner_shares` | 24 GB shares of a GPU |
| `planner_approval_rules` | per role: `automatic` or `manual`, threshold percent (85) |
| `planner_reservations` | one calendar for every kind: `block`, `lab`, `catch_up`, `practice`, `personal`; a generated `priority` column in that order; state; GPU minutes needed and offered; `slots_per_student`; `series_id` for a semester timetable; `override` needs a reason |
| `planner_groups`, `planner_group_members` | rotation groups of one reservation; a student is in one group per reservation |
| `planner_turns` | one row per seat held: share, slot (0 to 3), time, state |
| `planner_seat_events` | joined, left, gave back, missed, reassigned, swapped, extended, memory exceeded, stopped |

Guarantees in the database:

* `planner_turns_no_double_booking`: an exclusion constraint on (share, slot, time) for live turns. A share has 4 slots of 6 GB; a student needing a whole share takes 4 slot rows, so 4, 2 or 1 students a share all use the same unit and can never overlap. Two batches may overlap in time on different slots.
* `planner_turns_outside_blocks`: a live turn inside a confirmed block is refused unless its reservation is overridden, and an override needs a reason.
* `planner_reservations_keep_confirmed_labs`: a confirmed lab is cancelled only with a named person and a reason.

### Contracts (`crates/plugins/studio-planner`)

* `contract.rs`: wire types in camelCase JSON: `Experiment`, `Measurement`, `Reservation`, `Turn`, `LabRequest` (with `repeatWeeks` for a semester), `PersonalRequest`, `BlockRequest`, `Decision` (`approved`, `needs_admin`, `alternatives`), `Alternative` (`other_time`, `longer_lab`, `smaller_groups`, `ask_admin`), `PlanPreview`.
* `capacity.rs`: pure planner arithmetic shared by every package: `slots_per_student` from measured memory plus margin, `seats`, `rotation`, `gpu_minutes_needed`, `gpu_minutes_offered`, `fits` at the threshold, and `check`.
* `settings.rs`: `PlannerSettings`, stored as the `planner` row of `studio_settings`, with every unconfirmed default above.

HTTP routes, under `/api/planner`, are added by package C with the OpenAPI entries alongside, because the host test `every_plugin_address_the_web_calls_is_served` refuses documented paths that are not served:

| Method and path | Body | Answer |
|---|---|---|
| `POST /api/planner/preview` | `LabRequest` | `PlanPreview` |
| `POST /api/planner/labs` | `LabRequest` | `PlanPreview` with reservations saved |
| `POST /api/planner/requests` | `PersonalRequest` | `Reservation` |
| `POST /api/planner/blocks` | `BlockRequest` | `Reservation` (admin) |
| `GET /api/planner/calendar?from&to` | | `Reservation[]` |
| `GET /api/planner/reservations/{id}/turns` | | `Turn[]` |
| `POST /api/planner/reservations/{id}/decide` | approve or decline with reason | `Reservation` (admin) |
| `POST /api/planner/reservations/{id}/cancel` | reason | `Reservation` |
| `GET`/`PUT /api/planner/settings` | `PlannerSettings` | admin |
| `GET`/`PUT /api/planner/approval-rules` | per role mode | admin |

## Decisions

| Decision | Evidence |
|---|---|
| Start from `origin/cluster-full-studio`, not `main` | Brief; `git log` shows PR 143 and 144 commits on it |
| CI runs on every pull request whatever the base, so package PRs get real CI | `.github/workflows/ci.yml` has `on: pull_request` with no branch filter |
| One seat unit: a slot of a quarter share (6 GB). Students per share map to 1, 2 or 4 slots | Lets one exclusion constraint prevent double booking for every group size; tested in `tests/schema.rs` |
| Blocks are reservations of kind `block`, enforced by trigger | One calendar for everything as the brief asks; a trigger is needed because exclusion constraints cannot span two tables |
| A new crate `studio-planner` holds the contracts rather than `studio-booking` | `studio-booking` models researcher MIG slices with one booking per person (`booking_bookings_one_waiting_per_person`); the lab calendar has different rules, and the old GPU-hours pages are being removed |
| Settings stored in the existing `studio_settings` table under `planner` | `0032_studio_settings` already holds named JSON settings with who saved them |
| Routes and OpenAPI arrive with package C, not A | `crates/studio-server/tests/host/declared.rs` fails on documented paths that are not served |
| Migration numbers reserved per package: B 0070, C 0071, D 0072, F 0073, H 0074, E 0075, G 0076, I 0077 | Parallel packages cannot collide on sqlx version numbers |
| Turn slot alignment and one live turn per student are enforced by the planner service (package C), not the schema | A 2-slot student holds two rows, so a per-user exclusion would refuse valid plans; noted by the package A reviewer |
| A person with several roles sees the menu of the highest role (Admin, Faculty or Management, Researcher, Student) | Package B; one menu of 7-8 entries per role as the brief asks |
| The researcher-phase switch hides screens but leaves APIs served | Approvals still reads whole-GPU requests from the queue; no personal data exposed (reviewer of #148) |
| Plugins reach planner arithmetic and experiments through ports (studio_ports::planning::SeatPlanner, studio_ports::experiments) implemented by the host | Structure test no_plugin_crate_depends_on_another_plugin_crate forbids plugin-to-plugin dependencies |
| Notebook AI lives in studio-chat | It already holds the inference backend, gateway meter and roster (package F) |
| AI-written share shown to mentors is counted by the server on accept; notebook cell marks are advisory | Cell metadata is editable by the student (reviewer of #146) |
| Students request practice only; catch-up waits for an admin; personal use is staff-only with the practice quota; requests start within 14 days, at most 3 open (settings) | Reviewer of #147 showed students could crowd out labs |
| Booking and practice requests serialise on one advisory lock | Keeps the weekly quota and one-seat-per-student rule safe under concurrency (#147) |
| SMTP stays in server config with the password in a secret file, not editable in Settings | Editing it in the UI would store the mail password in the database (#150) |
| Disabling an account queues durable clean-up jobs in the same transaction, and lab tokens and the notebook proxy refuse disabled users directly | In-process events are not durable (reviewer of #150) |
| A freed multi-slot seat is reassigned whole to one waiter, never split | Each piece must remain a valid seat size (reviewer of #152) |
| GPU sessions are reaped by a server job every minute, not only by the student's browser | A student who closes the tab must not keep a GPU (reviewer of #152) |
| Approval rule keys use the existing role keys `admin`, `faculty`, `student` | `0015_roles.up.sql` |

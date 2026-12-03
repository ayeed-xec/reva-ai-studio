# REVA AI Studio — Security Review (WP-51)

Reviewed: `main` at the merge of WP-31 (2 December 2026). Scope: `crates/studio-auth`, `crates/studio-server`, every plugin under `crates/plugins/`, the adapters in `crates/studio-cluster`, and `deploy/rivo/`.

The host mounts eight plugins today (`registry::compiled_in`): admin, chat, labs, gateway, monitoring, notifications, people, releases. Booking, grading, fine-tune and sample are on `main` as crates but are not mounted, so their routes are not reachable yet. Their findings are listed so they are closed before they are mounted.

Severity: **high** means a student or an outside site can take over an account, forge a score or reach the host; **medium** weakens a control the threat table promises; **low** is defence in depth.

## 1. Threat table, control by control

| Threat | Control on `main` | Evidence | Status |
|---|---|---|---|
| A student uses a cluster token to reach other namespaces | The cluster token is read from a file only the service can read, held as `SecretString`, and never returned by any route. The Kubernetes adapter only acts on namespaces listed in configuration. | `studio-auth` `refuses_a_secret_file_every_user_can_read`; `studio-cluster` `namespaces_outside_the_configured_list_never_reach_the_cluster`; `studio-server` `no_configured_secret_reaches_the_log_at_debug_level` | Held. The cluster-side RBAC for the service account is not in this repository: finding L5. |
| A student fakes a score | Scores come from a server-side grading run in a fresh container; outputs the student edited are discarded. | `studio-grading` `a_submission_that_edits_its_own_outputs_scores_the_same_as_its_rerun`, `checks_the_notebook_defines_for_itself_are_not_scored` | **Not held**: the notebook's own code runs in the same Python kernel as `checks.py` and can rewrite the report. Finding H2. |
| A notebook is used to attack REVA AI Studio or the cluster | Student containers: non-root `student` user, read-only root, `cap_drop ALL`, `no-new-privileges`, memory, CPU and process limits, a Docker network that reaches only the edge proxy, home volume only (`deploy/rivo/jupyterhub/jupyterhub_config.py`, `notebook-firewall.sh`). | CI job "Notebook pilot", step "Student containers are isolated" (`deploy/rivo/jupyterhub/checks/isolation.py`) | **Not held** in the browser: notebook servers are served from the Studio origin. Finding H1. |
| A fine-tune pod escapes | Fine-tune jobs run with `privileged: false`, `allowPrivilegeEscalation: false`, all capabilities dropped, `runAsNonRoot`, `RuntimeDefault` seccomp, no service account token, no host path or host network. | `studio-finetune` `no_template_starts_a_privileged_pod_for_a_student`, `no_template_starts_a_privileged_pod_for_a_researcher`, `the_escalation_check_finds_each_kind_of_privilege` | Held for fine-tune. The shared Kubernetes adapter sets none of this: finding M5. |
| Lab access tokens are replayed | Tokens are 32 random bytes, stored only as a SHA-256 hash, bound to the person who minted them, revocable by that person, and expire after 12 hours. | `studio-gateway` `a_lab_token_works_only_for_the_person_it_was_minted_for`, `a_revoked_lab_token_is_refused`, `a_lab_token_expires_after_twelve_hours` | Partly held: any lab id can be minted (M4); tokens are not revoked when the notebook stops (L4). |
| One student starves a class | One request in flight per person, a bounded queue that answers 429 with the position, live-class requests ahead of the playground. | `studio-gateway` `one_person_has_one_request_in_flight_at_a_time`, `a_queue_longer_than_the_budget_answers_429_with_the_position`, `a_live_class_request_goes_ahead_of_an_earlier_playground_request` | Held, except M4. |
| Cross-site request forgery | Session cookie `__Host-studio_session`: `Secure`, `HttpOnly`, `SameSite=Lax`, `Path=/`. OIDC sign-in state is bound to the browser that started it. **Added in this PR:** every write a browser sends from another site (`Sec-Fetch-Site` other than `same-origin`/`none`, or an `Origin` that is not this host) is refused before it reaches a handler or the audit log. | `studio-auth` `sets_a_secure_http_only_same_site_session_cookie`, `refuses_a_callback_for_a_sign_in_another_browser_started`; `studio-server` `refuses_a_change_a_browser_sends_from_another_site`, `accepts_a_change_from_the_studio_page_or_a_program`, `refuses_signing_out_from_another_site` | Fixed (M2). |
| Server-side request forgery through the proxy | Every adapter builds URLs from a base in `studio.toml` and adds path segments through `Url::path_segments_mut` (JupyterHub, Prometheus) or validated names (Kubernetes namespaces and workload names). The Teams webhook comes from a secret file and must be `https`. No route takes a host or URL from the request. | `studio-cluster` `hub_url_that_is_not_http_is_refused`, `namespaces_outside_the_configured_list_never_reach_the_cluster`; `crates/studio-messaging/src/teams.rs` | Held. Prometheus may be `http`: L3. |
| Secrets in logs | Secrets are `SecretString` with a redacting `Debug` and no `Display`; outbound errors are logged `without_url`. **Added in this PR:** a test that runs the host at debug level with a cluster token, a Teams webhook, an SMTP password and a local admin password configured, signs in (once with a wrong password), calls Prometheus and both notifiers, signs out, and searches every captured log line and error for each secret and for the session cookie. | `studio-auth` `debug_output_never_contains_the_value`; `studio-server` `no_configured_secret_reaches_the_log_at_debug_level` | Held. |
| Unrecorded admin action | Every write passes the audit middleware before its handler; nothing is changed if the audit row cannot be written. | `studio-server` structure test `routes_are_mounted_only_by_the_audited_host_router`; host test `every_admin_write_appears_in_the_audit_log_with_who_made_it` | Held. |

## 2. Further checks the work package names

| Check | Result | Evidence |
|---|---|---|
| Session cookie flags | `__Host-` prefix, `Secure`, `HttpOnly`, `SameSite=Lax`, 12 hour `Max-Age`; the server keeps only a SHA-256 of the token and deletes it on sign-out. | `sets_a_secure_http_only_same_site_session_cookie`, `signing_out_ends_the_session`, `a_session_ends_when_its_lifetime_is_over` |
| CSRF on every state-changing route | One layer in `studio-server/src/router.rs` covers every non-GET route, the sign-in and sign-out routes included. | tests listed in section 1 |
| Sign-in rate limiting and lockout | **Added in this PR**: after five wrong passwords in a row an account is paused for 15 minutes, even for the right password; the answer is 429 with a plain sentence. A right password before the fifth mistake clears the count. Unknown usernames are counted the same way, so the pause does not reveal which accounts exist. | `studio-auth` `pauses_an_account_after_five_wrong_passwords_even_for_the_right_one`, `a_right_password_before_the_fifth_mistake_signs_in`, unit tests in `throttle.rs` |
| Password hashing | Argon2id with the library defaults (19 MiB memory, 2 passes, 1 lane: the OWASP minimum), a random salt per password, at least 12 characters, a dummy hash for unknown usernames so timing does not reveal accounts. | `stores_argon2id_hashes`, `refuses_a_wrong_password_and_an_unknown_username_alike`, `refuses_a_password_shorter_than_twelve_characters` |
| A permission on every route of every plugin | `Routes::route` cannot be called without a permission, and the registry refuses a permission the plugin did not declare. **Added in this PR:** a test that builds the production plugin set from `registry::compiled_in`, walks every mounted path with every method, and proves each one answers 401 to a stranger and 403 to every persona that holds none of its permissions. | `studio-server` `every_production_route_refuses_strangers_and_personas_without_its_permission`, `every_mounted_route_refuses_a_caller_without_its_permission` |
| Path traversal in static serving | `tower-http` `ServeDir` refuses `..` in any encoding. | `studio-server` `the_web_app_folder_never_serves_a_file_outside_it` (added) |
| Path traversal in blob and lab bundle paths | `BlobKey` refuses `.`/`..` segments and anything outside `[A-Za-z0-9._-]`; lab file names may not start with `.`. | `BlobKey` doctest in `studio-ports/src/blobs.rs`; `studio-labs` `bundle_file_names_cannot_leave_the_version_folder`, `the_directory_store_passes_the_file_store_contract` |
| SSRF in adapters | No adapter takes a URL from user input (section 1). | as above |
| Security headers | **Added in this PR** on every answer the host gives (API, web app, health): `Content-Security-Policy` with `default-src 'self'`, `object-src 'none'`, `base-uri 'self'`, `form-action 'self'`, `frame-ancestors 'none'`; `X-Content-Type-Options: nosniff`; `Referrer-Policy: strict-origin-when-cross-origin`. nginx adds `X-Frame-Options: SAMEORIGIN` (the notebooks page frames JupyterLite from the same origin). HSTS is missing: L1. | `every_answer_carries_the_browser_security_headers` |
| Grading container isolation (`[grading] docker`) | `docker run --network none --read-only --tmpfs /tmp --memory 1g --memory-swap 1g --cpus 1 --pids-limit 256 --cap-drop ALL --security-opt no-new-privileges --user 65534:65534`, a fixed image name checked for shape, a time limit with a forced remove. The container is sound; what runs inside it is not (H2). | `crates/plugins/studio-grading/src/docker.rs`; live tests in `tests/docker_live.rs` |
| Fine-tune pod spec | No `privileged`, `hostPath`, `hostNetwork`/`hostPID`/`hostIPC` or added capabilities. | section 1 |
| Gateway access keys | Hashed at rest (SHA-256), scoped to one person and one lab, revocable by their owner, 12 hour life. They work only together with that person's session. | section 1 |
| `cargo deny` | `deny.toml` exists (advisories, yanked, licences, sources); CI job "Rust gate" runs `cargo deny check`. It failed on `main` because `pin-project-lite 0.2.18` is yanked; this PR moves `Cargo.lock` to 0.2.19. | `.github/workflows/ci.yml` step "Dependency policy" |
| `npm audit` | **Added in this PR**: CI job "Web gate" runs `npm audit --audit-level=high` after install and fails on a high or critical advisory. Today it reports no vulnerabilities. | `.github/workflows/ci.yml` step "Dependency audit" |

## 3. Findings

### High

**H1 — Student notebook servers share the Studio origin.** Open. Owner: WP-13 (JupyterHub pilot), with WP-52 for the nginx site.
`deploy/rivo/jupyterhub/nginx/jupyter-location.conf` serves `/jupyter/` on the same host as REVA AI Studio. A student controls the process behind `/jupyter/user/<name>/`: they can replace it with their own web server. Anyone who opens that address (a faculty member reviewing work, an admin) sends their `__Host-studio_session` cookie to it, and any script it serves runs with the Studio origin, so it can call every API as that person. `HttpOnly` and the new cross-site check do not help, because the request is same-origin.
Proposed fix: serve notebook servers from their own host name (for example `notebooks.rivo.race.reva.edu.in`), so the host-only `__Host-` cookie is never sent there and the cross-site check added here refuses its writes. Until then, strip `__Host-studio_session` from the `Cookie` header in the `/jupyter/` location and do not let students start the pilot.

**H2 — A notebook can forge its own grading report.** Fixed in PR #35 (grading checks run outside the student's kernel). Original finding follows.
`grade.py` appends the checks as a last cell and runs them in the same IPython kernel that has just run the student's code. That code can register an input transformer or a `pre_run_cell` hook, which sees the harness cell, including its random marker, and can replace it with one that prints every check as passed. The report is then trusted.
Proposed fix: run the check functions in the driver process, not in the kernel. The driver executes the student's cells, then reads the values each check needs from the kernel as JSON through `user_expressions`, and runs `checks.py` itself, so no student code runs in the process that writes the report.

### Medium

**M1 — No limit on sign-in attempts.** Fixed in this PR (`crates/studio-auth/src/throttle.rs`, `http.rs`). Tests: `pauses_an_account_after_five_wrong_passwords_even_for_the_right_one`, `a_right_password_before_the_fifth_mistake_signs_in`, five unit tests in `throttle.rs`.

**M2 — Writes were protected only by `SameSite=Lax`.** Fixed in this PR (`crates/studio-server/src/browser.rs`). `SameSite` treats every `*.reva.edu.in` host as the same site, so any page on another university host could post to Studio with the visitor's cookie. The threat table asks for a custom header on writes; that needs the web client to send it, which is outside this package, so the host instead refuses any write a browser marks as coming from another site or origin. Programs that send no browser headers (SDKs, `curl`) are unaffected. Tests listed in section 1.

**M3 — No Content-Security-Policy or `frame-ancestors`.** Fixed in this PR (`browser.rs`). Test: `every_answer_carries_the_browser_security_headers`.

**M4 — Any lab id can be used to get a lab access token.** Open. Owner: WP-22 (Gateway).
`POST /api/gateway/tokens` accepts any `lab_id` and does not check that the lab is assigned to the caller. A student can get an access token for a lab with larger caps, or for a lab id that does not exist, and get the graded-work class ahead of the playground (`a_lab_without_caps_of_its_own_uses_the_defaults_as_graded_work`). This undoes the playground caps that keep one student from starving a class.
Proposed fix: mint only for labs the labs plugin has assigned to the caller, through the event bus or a port, since the gateway may not read the labs tables; answer 403 with "This lab is not assigned to you" otherwise.

**M5 — Workloads started through the Kubernetes adapter carry no security context.** Fixed in PR #35 (workloads get a safe default security context; `crates/studio-cluster/tests/kubernetes/workloads.rs`). Original finding follows.
`crates/studio-cluster/src/kubernetes/manifest.rs` builds pods and jobs without `runAsNonRoot`, `allowPrivilegeEscalation: false`, `capabilities.drop: [ALL]` or a seccomp profile, so a container runs as whatever user its image names, with the runtime's default capabilities. Fine-tune builds its own hardened manifest; booking (WP-31) workloads would use this one.
Proposed fix: set the same pod and container security context as `studio-finetune/src/job.rs`, and reuse that crate's escalation check as a test in `studio-cluster`.

### Low

**L1 — No `Strict-Transport-Security`.** Open. Owner: WP-52. Add `add_header Strict-Transport-Security "max-age=31536000" always;` to the TLS server block. Since the host now sends `X-Content-Type-Options` and `Referrer-Policy` itself, the nginx copies of those two can be dropped to avoid sending each header twice.

**L2 — Sign-in limits are per username and per process.** Open. Owner: WP-52. The pause in M1 stops guessing one account's password; it does not stop one address trying one password against many accounts, and it resets when the server restarts. Add an nginx `limit_req` zone on `/api/auth/` (for example 10 requests a minute per address with a small burst).

**L3 — Prometheus may be reached over plain `http` with the cluster token.** Open. Owner: WP-12 (Prometheus). `PrometheusApi::new` accepts `http` endpoints and sends the bearer token on them. Accept `http` only for a loopback address.

**L4 — Lab tokens are not revoked when the notebook stops.** Open. Owner: WP-23 (Notebooks). The threat table promises this; until the notebooks plugin exists, the 12 hour expiry is the only end.

**L5 — The service account's namespace scope is not in the repository.** Open. Owner: WP-10, with MiPhi. The RBAC for the REVA AI Studio service account (`deploy/cluster/` in the build plan) is not on `main`, so "namespace-scoped" can only be checked on the cluster.

## 4. Summary

| Severity | Fixed in this PR | Open, with owner |
|---|---|---|
| High | 1 (H2, PR #35) | 1 (H1 WP-13/WP-52) |
| Medium | 4 (M1, M2, M3, M5 PR #35) | 1 (M4 WP-22) |
| Low | 0 | 5 (L1 WP-52, L2 WP-52, L3 WP-12, L4 WP-23, L5 WP-10) |

No high finding is without an owner. H1 must be closed before students use the rivo pilot.

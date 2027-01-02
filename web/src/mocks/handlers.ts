import { delay, http, HttpResponse } from "msw";
import type { ShellNav } from "../api/client";
import { r0StudentNav } from "./navigation";
import { aidaptivCapacity, gpuBoard, historyBoard, overview, releasePlan, studentModel, tokenEvents, users } from "./r0";

export function serveShellNav(nav: ShellNav) {
  return http.get("*/api/shell/nav", () => HttpResponse.json(nav));
}

export function failShellNav(status: number, message: string) {
  return http.get("*/api/shell/nav", () =>
    HttpResponse.json({ message }, { status }),
  );
}

export function failApi(
  path: string,
  status: number,
  message: string,
  method: "get" | "post" = "get",
) {
  return http[method](`*${path}`, () =>
    HttpResponse.json({ code: "refused", message }, { status }),
  );
}

export function serveApi(path: string, body: object) {
  return http.get(`*${path}`, () => HttpResponse.json(body));
}

export function holdApi(path: string) {
  return http.get(`*${path}`, async () => {
    await delay("infinite");
    return HttpResponse.json({});
  });
}

export function streamChat(events: readonly string[]) {
  return http.post("*/api/chat/completions", () => {
    const encoder = new TextEncoder();
    const stream = new ReadableStream<Uint8Array>({
      start(controller) {
        for (const event of events) {
          controller.enqueue(encoder.encode(event));
        }
        controller.close();
      },
    });
    return new HttpResponse(stream, {
      headers: { "content-type": "text/event-stream" },
    });
  });
}

let signedIn = true;

export const handlers = [
  http.get("*/api/shell/nav", () =>
    signedIn
      ? HttpResponse.json(r0StudentNav)
      : HttpResponse.json({ error: "not_signed_in" }, { status: 401 }),
  ),
  http.get("*/api/auth/sign-in-method", () =>
    HttpResponse.json({ method: "local", emergency: false }),
  ),
  http.post("*/api/auth/local/sign-in", () => {
    signedIn = true;
    return new HttpResponse(null, { status: 204 });
  }),
  http.post("*/api/auth/sign-out", () => {
    signedIn = false;
    return new HttpResponse(null, { status: 204 });
  }),
  serveApi("/api/auth/me", {
    id: "0190c4a2-3333-7000-8000-000000000003",
    display_name: "Aarav Sharma",
    roles: ["Student"],
    permissions: ["chat.use", "releases.view", "shell.navigate"],
    everywhere: ["chat.use", "releases.view", "shell.navigate"],
    labs: [],
    batches: [],
  }),
  serveApi("/api/admin/contact", { contact: null }),
  serveApi("/api/settings/sign-in", {
    redirect_uri: "https://studio.example.edu/api/auth/oidc/callback",
    emergency_admin: "studio.emergency",
    now: { method: "local", source: "file", turned_on: null, failed_to_start: false },
    file: { mode: "local", issuer: null, client_id: null, access_contact: null },
    draft: null,
    rules: {
      accepted_domains: ["reva.edu.in", "race.reva.edu.in"],
      default_role: "inference_only",
      roles: [{ key: "inference_only", name: "Inference only" }],
      groups: [],
      file_groups: [],
    },
  }),
  serveApi("/api/notifications/preferences", {
    channel: "email",
    teams_channel: null,
    quiet_hours: null,
    utc_offset_minutes: 330,
    teams_channels: [],
    email_ready: true,
  }),
  serveApi("/api/notifications/inbox", { messages: [], unread: 0, email_ready: true }),
  serveApi("/api/labs/assigned", { labs: [] }),
  serveApi("/api/planner/messages", { messages: [] }),
  serveApi("/api/planner/me/next-turn", { turn: null }),
  serveApi("/api/planner/practice", { weekMinutes: 60, usedMinutes: 0, remainingMinutes: 60, weekStartsAt: "2027-01-04T00:00:00Z", requests: [] }),
  serveApi("/api/chat/models", { models: [{ id: studentModel, tier: 'student' }], tiers: [], embedding_models: [] }),
  serveApi("/api/chat/tutoring/batches/:batch", { strictness: "standard", can_set: true }),
  serveApi("/api/chat/notebook-ai/batches/:batch/usage", { students: [] }),
  serveApi("/api/chat/notebook-ai/help", { help: "full", actions: ["explain", "hint", "write_code", "check", "fix_error"], mark_ai_cells: true }),
  serveApi("/api/chat/teaching", { mode: "tutor", strictness: "standard" }),
  serveApi("/api/gateway/playground-limits", { caps: { prompt_tokens: 2048, completion_tokens: 512 }, personal: false }),
  serveApi("/api/gateway/access-keys/guide", {
    base_url: null,
    keys_per_person: 5,
    default_lifetime_days: 90,
    max_lifetime_days: 180,
    requests_per_minute: 60,
    role: "Student",
    daily_tokens: null,
    used_today: 0,
    resets_at: "2026-12-05T18:30:00Z",
  }),
  serveApi("/api/gateway/access-keys/usage", {
    from: "2026-11-06",
    to: "2026-12-05",
    totals: { requests: 0, refused: 0, input_tokens: 0, output_tokens: 0 },
    by_key: [],
    by_person: [],
    truncated: false,
  }),
  serveApi("/api/booking/sizes", { sizes_gb: [24, 48] }),
  serveApi("/api/insights/summary-mail", { subscribed: false }),
  serveApi("/api/chat/conversations", { conversations: [] }),
  http.post("*/api/chat/conversations", async ({ request }) => {
    const form = (await request.json()) as { model: string; turns: { question: string }[] };
    const at = "2026-12-05T05:00:00Z";
    return HttpResponse.json(
      { id: "0190c4a2-7777-7000-8000-000000000001", title: form.turns[0]?.question ?? "", ...form, created_at: at, updated_at: at },
      { status: 201 },
    );
  }),
  http.put("*/api/chat/conversations/:id", async ({ request, params }) => {
    const form = (await request.json()) as { model: string; turns: { question: string }[] };
    const at = "2026-12-05T05:00:00Z";
    return HttpResponse.json({ id: String(params.id), title: form.turns[0]?.question ?? "", ...form, created_at: at, updated_at: at });
  }),
  streamChat(tokenEvents(["Gradient", " descent", " steps", " downhill."])),
  serveApi("/api/monitoring/overview", overview),
  serveApi("/api/monitoring/gpus", gpuBoard),
  http.get("*/api/monitoring/history", ({ request }) =>
    HttpResponse.json(historyBoard(new URL(request.url).searchParams.get("range"))),
  ),
  serveApi("/api/monitoring/workloads", { problem: null, workloads: [] }),
  serveApi("/api/monitoring/serving", { problem: null, models: [] }),
  serveApi("/api/monitoring/alerts", { checked_at: null, alerts: [], cluster: [], cluster_problem: null }),
  serveApi("/api/clusterops/sessions/capacity", aidaptivCapacity),
  serveApi("/api/people/users", { users }),
  serveApi("/api/releases/status", releasePlan),
  serveApi("/api/people/grants/approvals", { requests: [] }),
  serveApi("/api/people/grants/endorsements", { requests: [] }),
  serveApi("/api/people/grants/mine", {
    balance: { granted_minutes: 0, used_minutes: 0, remaining_minutes: 0, next_expiry: null },
    requests: [],
  }),
  serveApi("/api/people/cohorts", { cohorts: [] }),
  serveApi("/api/people/me/staff-details", { employee_id: null, department: null, phone: null }),
  serveApi("/api/people/users/:user/staff-details", { employee_id: null, department: null, phone: null }),
  serveApi("/api/settings/connections", { cards: [] }),
  serveApi("/api/settings/langfuse", {
    enabled: false,
    host: null,
    public_key: null,
    sample_rate: 1,
    capture_content: true,
    from: "missing",
    saved: null,
    secret_key: { from: "missing", set: null },
    dropped: 0,
  }),
  serveApi("/api/clusterops/monitoring/checks", { checks: [] }),
  serveApi("/api/clusterops/areas", { dry_run_only: false, areas: [] }),
  serveApi("/api/queue/waiting", { free_shares: null, booked_shares: null, jobs: [] }),
  serveApi("/api/labs/labs", { labs: [] }),
  serveApi("/api/labs/class-slots", { class_slots: [] }),
  http.get("*/api/labs/labs/:lab/versions/:version/experiments", () =>
    HttpResponse.json({
      experiments: [],
      readiness: { trial_passed: false, seats: null, warnings: [] },
      changes: null,
    }),
  ),
  serveApi("/api/grading/assignments", { assignments: [] }),
  serveApi("/api/grading/my/assignments", { assignments: [] }),
  serveApi("/api/finetune/runs", { runs: [], cluster_reachable: true }),
  serveApi("/api/people/teaching/cohorts", {
    cohorts: [
      {
        id: "0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4d01",
        name: "CSE 3A",
        programme: null,
        year_of_study: 3,
        enrolled: 30,
        faculty: [],
      },
    ],
  }),
  serveApi("/api/people/batch-requests/mine", { request: null }),
  serveApi("/api/finetune/run-options", {
    scope: "research",
    templates: [],
    models: [],
    bookings: [
      {
        id: "0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4c01",
        slice: "R1",
        memory_gib: 48,
        starts_at: "2026-12-01T08:30:00Z",
        ends_at: "2026-12-01T10:30:00Z",
      },
    ],
    continuable: [],
    class: null,
    can_open_lab_windows: false,
    aidaptiv: null,
  }),
];

export function resetMockSession() {
  signedIn = true;
}

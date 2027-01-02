import { screen, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import { serveApi } from "../../mocks/handlers";
import { r0AdminNav } from "../../mocks/navigation";
import { server } from "../../mocks/server";
import { renderStudio } from "../../test/renderStudio";
import { plugins } from "..";
import { dayOffset, termStart, type GpuUsageReport } from "./usageApi";

const path = "/admin/monitoring/usage";
const asha = "0190c4a2-4444-7000-8000-000000000001";
const gib = 1024 ** 3;

const report: GpuUsageReport = {
  from: "2026-11-30",
  to: "2026-12-01",
  bucket: "day",
  people: 2,
  gpu_hours: 4.5,
  sessions: 3,
  series: [
    { start: "2026-11-30", gpu_hours: 2.5, people: 1 },
    { start: "2026-12-01", gpu_hours: 2, people: 1 },
  ],
  rows: [
    {
      user_id: asha,
      name: "Asha Rao",
      email: "asha@reva.edu.in",
      role: "student",
      batches: "BTech AI 2026",
      gpu_hours: { gpu: 2, "mig-1g.24gb": 0.5 },
      total_gpu_hours: 2.5,
      sessions: 2,
      last_used_at: "2026-11-30T06:30:00Z",
    },
    {
      user_id: "0190c4a2-4444-7000-8000-000000000002",
      name: "Chitra Nair",
      email: null,
      role: "researcher",
      batches: null,
      gpu_hours: { aidaptiv: 2 },
      total_gpu_hours: 2,
      sessions: 1,
      last_used_at: "2026-12-01T09:00:00Z",
    },
  ],
};

const unattributed = {
  window_days: 10,
  problem: null,
  pods: [
    {
      namespace: "reva-finetune",
      pod: "aidaptiv-test-researcher",
      memory_byte_hours: 120 * gib,
    },
  ],
};

function asAdmin(permissions: string[]) {
  return serveApi("/api/auth/me", {
    id: "0190c4a2-3333-7000-8000-000000000001",
    display_name: "Lakshmi Anand",
    roles: ["Admin"],
    permissions,
    everywhere: permissions,
    labs: [],
    batches: [],
  });
}

function serveUsage(seen: URLSearchParams[] = []) {
  return [
    http.get("*/api/monitoring/usage", ({ request }) => {
      seen.push(new URL(request.url).searchParams);
      return HttpResponse.json(report);
    }),
    serveApi("/api/monitoring/usage/unattributed", unattributed),
  ];
}

describe("gpu usage by person", () => {
  it("lists_each_person_with_hours_per_kind_of_gpu_and_opens_them_on_people", async () => {
    server.use(...serveUsage());
    renderStudio({ plugins, nav: r0AdminNav, path });

    const table = await screen.findByRole("table", {
      name: "GPU-hours by person",
    });
    const ashaRow = within(table).getByRole("row", { name: /Asha Rao/ });
    expect(
      within(ashaRow).getByRole("link", { name: "Asha Rao" }),
    ).toHaveAttribute("href", `/admin/users?person=${asha}`);
    expect(within(ashaRow).getByText("BTech AI 2026")).toBeInTheDocument();
    expect(within(ashaRow).getByText("2.5")).toBeInTheDocument();
    expect(within(ashaRow).getByText("0.5")).toBeInTheDocument();
    for (const heading of [
      "Whole GPU (GPU-h)",
      "GPU share (24 GB) (GPU-h)",
      "aiDAPTIV (GPU-h)",
    ]) {
      expect(
        within(table).getByRole("columnheader", { name: heading }),
      ).toBeInTheDocument();
    }
    expect(
      within(table).queryByRole("columnheader", { name: "GPU share (48 GB) (GPU-h)" }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByText(/^GPU use was highest on 30 Nov: 2\.5 GPU-hours by 1 person\.$/),
    ).toBeInTheDocument();
    expect(
      screen.getByText("People who used a GPU").nextSibling,
    ).toHaveTextContent("2");
    expect(
      screen.getByRole("img", { name: /GPU-hours and people by day/ }),
    ).toBeInTheDocument();
  });

  it("says_there_was_no_gpu_use_even_when_idle_days_arrive_with_hours", async () => {
    server.use(
      serveApi("/api/monitoring/usage", {
        ...report,
        people: 0,
        gpu_hours: 0,
        sessions: 0,
        series: report.series.map((point) => ({ ...point, gpu_hours: 24, people: 0 })),
        rows: [],
      }),
      serveApi("/api/monitoring/usage/unattributed", unattributed),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await screen.findByRole("heading", { name: "No GPU use in this period" })).toBeInTheDocument();
    expect(screen.queryByRole("table", { name: "GPU-hours by person" })).not.toBeInTheDocument();
  });

  it("asks_for_the_term_or_a_custom_range", async () => {
    const seen: URLSearchParams[] = [];
    server.use(...serveUsage(seen));
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path });
    await screen.findByRole("table", { name: "GPU-hours by person" });

    await user.click(screen.getByRole("radio", { name: "This term" }));
    await screen.findByRole("table", { name: "GPU-hours by person" });
    await user.click(screen.getByRole("radio", { name: "By week" }));

    const today = dayOffset(0);
    expect(seen[0]?.get("from")).toBe(dayOffset(-29));
    expect(seen.at(-1)?.get("from")).toBe(termStart(today));
    expect(seen.at(-1)?.get("to")).toBe(today);
    expect(seen.at(-1)?.get("bucket")).toBe("week");
  });

  it("shows_cluster_use_the_studio_did_not_start_as_unattributed", async () => {
    server.use(...serveUsage());
    renderStudio({ plugins, nav: r0AdminNav, path });

    const panel = await screen.findByRole("region", {
      name: "Cluster use not started by the studio",
    });
    expect(
      await within(panel).findByText("aidaptiv-test-researcher"),
    ).toBeInTheDocument();
    expect(within(panel).getByText("120.0")).toBeInTheDocument();
    expect(
      within(panel).getByText(/over the last 10 days/),
    ).toBeInTheDocument();
  });

  it("downloads_the_table_as_csv", async () => {
    let asked: URLSearchParams | undefined;
    server.use(
      ...serveUsage(),
      http.get("*/api/monitoring/usage/export", ({ request }) => {
        asked = new URL(request.url).searchParams;
        return HttpResponse.text("person_id,name\n", {
          headers: { "content-type": "text/csv" },
        });
      }),
    );
    Object.defineProperty(URL, "createObjectURL", {
      configurable: true,
      value: vi.fn(() => "blob:usage"),
    });
    Object.defineProperty(URL, "revokeObjectURL", {
      configurable: true,
      value: vi.fn(),
    });
    const download = vi
      .spyOn(HTMLAnchorElement.prototype, "click")
      .mockImplementation(() => undefined);
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path });

    await user.click(await screen.findByRole("button", { name: "Export CSV" }));

    expect(
      await screen.findByText(/with one row per person/),
    ).toBeInTheDocument();
    expect(download).toHaveBeenCalledOnce();
    expect(asked?.get("to")).toBe(dayOffset(0));
    download.mockRestore();
  });

  it("is_linked_from_monitoring_only_for_holders_of_the_usage_permission", async () => {
    server.use(
      asAdmin(["shell.navigate", "monitoring.view", "monitoring.view_usage"]),
    );
    renderStudio({ plugins, nav: r0AdminNav, path: "/admin/monitoring" });

    expect(
      await screen.findByRole("link", { name: "GPU usage by person" }),
    ).toHaveAttribute("href", "/admin/monitoring/usage");
  });

  it("is_not_linked_without_the_usage_permission", async () => {
    server.use(asAdmin(["shell.navigate", "monitoring.view"]));
    renderStudio({ plugins, nav: r0AdminNav, path: "/admin/monitoring" });

    expect(
      await screen.findByRole("heading", { name: "GPU overview" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("link", { name: "GPU usage by person" }),
    ).not.toBeInTheDocument();
  });
});

describe("term start", () => {
  it("is_the_first_of_january_or_july", () => {
    expect(termStart("2026-12-04")).toBe("2026-07-01");
    expect(termStart("2027-03-15")).toBe("2027-01-01");
  });
});

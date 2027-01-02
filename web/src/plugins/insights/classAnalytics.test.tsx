import { screen, waitFor, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import type { ShellNav } from "../../api/client";
import { serveApi } from "../../mocks/handlers";
import { server } from "../../mocks/server";
import { renderStudio } from "../../test/renderStudio";
import { plugins } from "..";
import { type ClassAnalytics, type ClassAnalyticsStudent, studentsCsv } from "./api";

const nav: ShellNav = {
  person: { display_name: "Fixture Mentor", roles: ["Faculty"] },
  sections: [
    {
      title: "Insights",
      entries: [{ plugin: "insights", path: "/reports/analytics", label: "Class analytics" }],
    },
  ],
};

const batch = "0190c4a2-5555-7000-8000-000000000001";
const lab = "0190c4a2-5555-7000-8000-000000000002";

const counts = {
  sessions: 2,
  marks: 4,
  completed: 1,
  present: 1,
  joined: 0,
  absent: 2,
  corrected: 1,
  attendance_rate: 0.5,
  completion_rate: 0.25,
};

function student(overrides: Partial<ClassAnalyticsStudent>): ClassAnalyticsStudent {
  return {
    user_id: "0190c4a2-5555-7000-8000-000000000010",
    name: "Generated Student 1",
    roll_number: "R01",
    batch_id: batch,
    batch_name: "Batch A",
    ...counts,
    marks: 2,
    absent: 0,
    attendance_rate: 1,
    completion_rate: 0.5,
    average_mark_percent: 90,
    ai_written_percent: 20,
    failed_checks: 0,
    gpu_minutes: 30,
    at_risk: false,
    reasons: [],
    ...overrides,
  };
}

const group = {
  id: batch,
  name: "Batch A",
  batch_name: "Batch A",
  ...counts,
  average_mark_percent: 90,
  ai_written_percent: 20,
  gpu_minutes_used: 60,
  gpu_minutes_planned: 80,
};

function figures(overrides: Partial<ClassAnalytics> = {}): ClassAnalytics {
  return {
    whole_studio: false,
    choices: [{ id: batch, name: "Batch A" }],
    batch: null,
    weeks: ["2026-11-23", "2026-11-30"],
    from: "2026-11-23",
    totals: { ...group, id: "00000000-0000-0000-0000-000000000000", name: "All batches", batch_name: "" },
    at_risk: 1,
    trend: [
      { week: "2026-11-23", batch_id: batch, batch_name: "Batch A", sessions: 1, attendance_rate: 0.5, completion_rate: 0.5 },
      { week: "2026-11-30", batch_id: batch, batch_name: "Batch A", sessions: 1, attendance_rate: 0.5, completion_rate: 0 },
    ],
    batches: [group],
    labs: [{ ...group, id: lab, name: "Generated lab" }],
    students: [
      student({
        user_id: "0190c4a2-5555-7000-8000-000000000011",
        name: "Generated Student 2",
        roll_number: "R02",
        absent: 2,
        attendance_rate: 0,
        at_risk: true,
        reasons: ["Absent from 2 labs"],
      }),
      student({}),
    ],
    ...overrides,
  };
}

describe("class analytics", () => {
  it("shows the figures, flags students at risk and filters them", async () => {
    const asked: string[] = [];
    server.use(
      http.get("*/api/insights/class-analytics", ({ request }) => {
        asked.push(new URL(request.url).search);
        return HttpResponse.json(figures());
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: "/reports/analytics" });

    expect(await screen.findByText("Students at risk")).toBeInTheDocument();
    expect(screen.getByText("60")).toBeInTheDocument();
    expect(screen.getByText("80 planned")).toBeInTheDocument();
    expect(screen.getByRole("table", { name: "Batches" })).toBeInTheDocument();

    await user.click(screen.getByRole("tab", { name: "Students (2)" }));
    const table = screen.getByRole("table", { name: "Students" });
    expect(within(table).getByText("At risk")).toBeInTheDocument();
    expect(within(table).getByText("Absent from 2 labs")).toBeInTheDocument();
    await user.click(screen.getByRole("checkbox", { name: "Only students at risk" }));
    expect(within(screen.getByRole("table", { name: "Students" })).queryByText("Generated Student 1")).toBeNull();

    await user.selectOptions(screen.getByLabelText("Batch"), batch);
    await waitFor(() => {
      expect(asked.at(-1)).toBe(`?batch=${batch}&weeks=8`);
    });
  });

  it("explains when the mentor has no batch", async () => {
    server.use(serveApi("/api/insights/class-analytics", figures({ choices: [], students: [], batches: [], labs: [], trend: [] })));
    renderStudio({ plugins, nav, path: "/reports/analytics" });
    expect(await screen.findByText("You do not mentor any batch yet")).toBeInTheDocument();
  });

  it("shows an empty state when no attendance is marked yet", async () => {
    server.use(serveApi("/api/insights/class-analytics", figures({ students: [], trend: [], at_risk: 0 })));
    const { user } = renderStudio({ plugins, nav, path: "/reports/analytics" });
    await user.click(await screen.findByRole("tab", { name: "Students (0)" }));
    expect(screen.getByText("No attendance marked yet")).toBeInTheDocument();
  });

  it("shows one plain state instead of empty figures when no lab has run", async () => {
    const none = figures();
    server.use(
      serveApi("/api/insights/class-analytics", {
        ...none,
        totals: { ...none.totals, sessions: 0, attendance_rate: null, completion_rate: null },
        students: [],
        trend: [],
        batches: [],
        labs: [],
        at_risk: 0,
      }),
    );
    renderStudio({ plugins, nav, path: "/reports/analytics" });
    expect(await screen.findByRole("heading", { name: "No lab sessions in these weeks" })).toBeInTheDocument();
    expect(screen.queryByText("Students at risk")).toBeNull();
    expect(screen.getByLabelText("Period")).toBeInTheDocument();
  });

  it("refuses a caller without the report permission", async () => {
    server.use(
      http.get("*/api/insights/class-analytics", () =>
        HttpResponse.json(
          { type: "about:blank", title: "Forbidden", status: 403, code: "forbidden", detail: "Not allowed" },
          { status: 403 },
        ),
      ),
    );
    renderStudio({ plugins, nav, path: "/reports/analytics" });
    expect(await screen.findByText("You do not have access to this page")).toBeInTheDocument();
  });

  it("writes a spreadsheet-safe csv", () => {
    const csv = studentsCsv([student({ name: "=Generated, Student", reasons: ["Absent from 2 labs"], at_risk: true })]);
    const [header, row] = csv.split("\r\n");
    expect(header).toContain("Attendance rate");
    expect(row).toContain(`"'=Generated, Student"`);
    expect(row).toContain("Absent from 2 labs");
  });
});

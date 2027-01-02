import { screen, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it } from "vitest";
import type { ShellNav } from "../../api/client";
import { serveApi } from "../../mocks/handlers";
import { server } from "../../mocks/server";
import { renderStudio } from "../../test/renderStudio";
import { plugins } from "..";
import { type ClassAnalytics, type InsightsReportOptions, mondayOf } from "./api";

const nav: ShellNav = {
  person: { display_name: "Fixture Mentor", roles: ["Faculty"] },
  sections: [
    {
      title: "Insights",
      entries: [
        { plugin: "insights", path: "/reports/weekly", label: "Weekly report" },
      ],
    },
  ],
};

const batch = "0190c4a2-5555-7000-8000-000000000001";

function options(
  overrides: Partial<InsightsReportOptions> = {},
): InsightsReportOptions {
  return {
    whole_studio: false,
    batches: [{ id: batch, name: "Batch A" }],
    week: "2026-11-30",
    subscribed: false,
    ...overrides,
  };
}

const nothing = {
  id: batch,
  name: "Batch A",
  batch_name: "Batch A",
  sessions: 0,
  marks: 0,
  completed: 0,
  present: 0,
  joined: 0,
  absent: 0,
  corrected: 0,
  attendance_rate: null,
  completion_rate: null,
  average_mark_percent: null,
  ai_written_percent: null,
  gpu_minutes_used: 0,
  gpu_minutes_planned: 0,
};

function figures(trend: ClassAnalytics["trend"] = []): ClassAnalytics {
  return {
    whole_studio: false,
    choices: [{ id: batch, name: "Batch A" }],
    batch: null,
    weeks: ["2026-11-16", "2026-11-23", "2026-11-30"],
    from: "2026-11-16",
    totals: nothing,
    at_risk: 0,
    trend,
    batches: [],
    labs: [],
    students: [],
  };
}

const taught = (week: string, attendance_rate: number | null) => ({
  week,
  batch_id: batch,
  batch_name: "Batch A",
  sessions: 2,
  attendance_rate,
  completion_rate: 0.5,
});

describe("weekly report", () => {
  beforeEach(() => {
    server.use(serveApi("/api/insights/class-analytics", figures()));
  });

  it("shows the figures of the chosen week with a plain reading of the chart", async () => {
    server.use(
      serveApi("/api/insights/weekly-report/options", options()),
      serveApi("/api/insights/class-analytics", figures([taught("2026-11-16", 0.6), taught("2026-11-30", 0.75)])),
    );
    renderStudio({ plugins, nav, path: "/reports/weekly" });

    expect(
      await screen.findByText(
        "In the week of 30 Nov, attendance in Batch A was 75%, up 15 points from the week of 16 Nov.",
      ),
    ).toBeInTheDocument();
    expect(screen.getByText("Attendance").nextSibling).toHaveTextContent("75%");
    const panel = screen.getByRole("region", { name: "Attendance up to this week" });
    expect(within(panel).getByRole("img")).toHaveAccessibleName(/minimum 60%, maximum 75%, latest 75%, no data in 1 week/);
  });

  it("does not show a rate that nobody has marked as zero", async () => {
    server.use(
      serveApi("/api/insights/weekly-report/options", options()),
      serveApi("/api/insights/class-analytics", figures([taught("2026-11-30", null)])),
    );
    renderStudio({ plugins, nav, path: "/reports/weekly" });

    expect((await screen.findByText("Attendance")).nextSibling).toHaveTextContent("No data");
    expect(screen.queryByText("0%")).not.toBeInTheDocument();
  });

  it("says when no lab took place and keeps the downloads", async () => {
    server.use(serveApi("/api/insights/weekly-report/options", options()));
    renderStudio({ plugins, nav, path: "/reports/weekly" });

    expect(await screen.findByText("No lab sessions took place in this week.")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Download Excel" })).toBeInTheDocument();
  });

  it("finds the Monday that starts the week of a date", () => {
    expect(mondayOf("2026-12-06")).toBe("2026-11-30");
    expect(mondayOf("2026-11-30")).toBe("2026-11-30");
  });

  it("offers Excel and PDF downloads for the chosen week and batch", async () => {
    server.use(serveApi("/api/insights/weekly-report/options", options()));
    const { user } = renderStudio({ plugins, nav, path: "/reports/weekly" });

    const excel = await screen.findByRole("link", { name: "Download Excel" });
    const pdf = screen.getByRole("link", { name: "Download PDF" });
    expect(excel.getAttribute("href")).toBe(
      "/api/insights/weekly-report?format=xlsx&week=2026-11-30",
    );
    expect(pdf.getAttribute("href")).toBe(
      "/api/insights/weekly-report?format=pdf&week=2026-11-30",
    );

    await user.selectOptions(screen.getByLabelText("Batch"), batch);

    expect(
      screen.getByRole("link", { name: "Download Excel" }).getAttribute("href"),
    ).toBe(
      `/api/insights/weekly-report?format=xlsx&week=2026-11-30&batch=${batch}`,
    );
  });

  it("saves the choice to have the report emailed", async () => {
    let saved: unknown = null;
    server.use(
      serveApi("/api/insights/weekly-report/options", options()),
      http.put("*/api/insights/weekly-report/mail", async ({ request }) => {
        saved = await request.json();
        return HttpResponse.json({ subscribed: true });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: "/reports/weekly" });

    await user.click(
      await screen.findByRole("checkbox", {
        name: "Email me the weekly report",
      }),
    );

    expect(saved).toEqual({ subscribed: true });
    expect(
      await screen.findByRole("checkbox", {
        name: "Email me the weekly report",
      }),
    ).toBeChecked();
  });

  it("tells a mentor without a batch that there is nothing to report", async () => {
    server.use(
      serveApi("/api/insights/weekly-report/options", options({ batches: [] })),
    );
    renderStudio({ plugins, nav, path: "/reports/weekly" });

    expect(
      await screen.findByText("You do not mentor any batch yet"),
    ).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Download Excel" })).toBeNull();
  });
});

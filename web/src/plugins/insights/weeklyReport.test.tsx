import { screen } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import type { ShellNav } from "../../api/client";
import { serveApi } from "../../mocks/handlers";
import { server } from "../../mocks/server";
import { renderStudio } from "../../test/renderStudio";
import { plugins } from "..";
import type { InsightsReportOptions } from "./api";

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

describe("weekly report", () => {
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

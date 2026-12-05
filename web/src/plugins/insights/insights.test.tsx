import { screen, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import type { ShellNav } from "../../api/client";
import { serveApi } from "../../mocks/handlers";
import { server } from "../../mocks/server";
import { renderStudio } from "../../test/renderStudio";
import { plugins } from "..";
import type { InsightsFilters, InsightsOverview, InsightsTopUsers } from "./api";
import { toCsv } from "./InsightTable";
import { indiaDay } from "./InsightsPage";

const nav: ShellNav = {
  person: { display_name: "Meera Iyer", roles: ["Management"] },
  sections: [
    {
      title: "Insights",
      entries: [{ plugin: "insights", path: "/insights", label: "Insights" }],
    },
  ],
};

const cohort = "0190c4a2-5555-7000-8000-000000000001";

function filters(namesShown: boolean): InsightsFilters {
  return {
    refreshed_at: "2026-12-04T06:30:00Z",
    names_shown: namesShown,
    roles: ["student", "faculty", "researcher", "admin", "management"],
    cohorts: [{ id: cohort, name: "BTech CSE 2026", department: "CSE" }],
    departments: ["CSE"],
    models: ["Qwen3.8-27B-FP8"],
  };
}

const overview: InsightsOverview = {
  from: "2026-11-05",
  to: "2026-12-04",
  totals: { active_users: 3, new_users: 1, sessions: 4, gpu_hours: 2.5, chat_turns: 6, requests: 8 },
  series: [
    { day: "2026-12-03", active: 2, weekly_active: 2, monthly_active: 2, new_users: 1, sessions: 2, gpu_hours: 2.5 },
    { day: "2026-12-04", active: 3, weekly_active: 3, monthly_active: 3, new_users: 0, sessions: 2, gpu_hours: 0 },
  ],
  retention: [],
};

function topUsers(name: string | null): InsightsTopUsers {
  return {
    by: "chat_turns",
    rows: [
      {
        person: {
          key: "P-3F9A0C1B2D",
          name,
          email: name === null ? null : "asha@reva.edu.in",
          role: "student",
          departments: "CSE",
          cohorts: "BTech CSE 2026",
        },
        chat_turns: 3,
        tokens: 1200,
        gpu_hours: 0,
        labs_completed: 1,
        finetune_runs: 0,
      },
    ],
  };
}

function serveBoard(namesShown: boolean, seen: URLSearchParams[] = []) {
  server.use(
    serveApi("/api/insights/filters", filters(namesShown)),
    http.get("*/api/insights/overview", ({ request }) => {
      seen.push(new URL(request.url).searchParams);
      return HttpResponse.json(overview);
    }),
    serveApi("/api/insights/top-users", topUsers(namesShown ? "Asha Rao" : null)),
  );
}

describe("insights", () => {
  it("opens_on_the_weekly_summary_when_the_link_asks_for_it", async () => {
    serveBoard(false);
    server.use(serveApi("/api/insights/summaries", { summaries: [] }));
    renderStudio({ plugins, nav, path: "/insights?tab=summary" });

    expect(await screen.findByRole("tab", { name: "Weekly summary", selected: true })).toBeInTheDocument();
    expect(await screen.findByText("No weekly summary yet")).toBeInTheDocument();
  });

  it("shows_pseudonyms_to_management_without_the_names_permission", async () => {
    serveBoard(false);
    const { user } = renderStudio({ plugins, nav, path: "/insights" });

    expect(
      await screen.findByText(/The same person keeps the same pseudonym in every table and period/),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: "Top users" }));
    const table = await screen.findByRole("table", { name: "Top users" });
    expect(within(table).getByText("P-3F9A0C1B2D")).toBeInTheDocument();
    expect(within(table).queryByText("Asha Rao")).not.toBeInTheDocument();
    expect(within(table).getByText("Student")).toBeInTheDocument();
    expect(within(table).queryByText("student")).not.toBeInTheDocument();
  });

  it("shows_names_to_people_who_may_see_them", async () => {
    serveBoard(true);
    const { user } = renderStudio({ plugins, nav, path: "/insights" });

    expect(await screen.findByText(/You can see people's names/)).toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: "Top users" }));
    const table = await screen.findByRole("table", { name: "Top users" });
    expect(within(table).getByText("Asha Rao")).toBeInTheDocument();
  });

  it("asks_for_the_chosen_period_batch_and_model", async () => {
    const seen: URLSearchParams[] = [];
    serveBoard(false, seen);
    const { user } = renderStudio({ plugins, nav, path: "/insights" });
    await screen.findByText("Active people");

    await user.click(screen.getByRole("radio", { name: "7 days" }));
    await user.selectOptions(screen.getByLabelText("Batch"), "BTech CSE 2026");
    await user.selectOptions(screen.getByLabelText("Model"), "Qwen3.8-27B-FP8");

    expect(seen[0]?.get("from")).toBe(indiaDay(-29));
    expect(seen[0]?.has("cohort")).toBe(false);
    const last = seen.at(-1);
    expect(last?.get("from")).toBe(indiaDay(-6));
    expect(last?.get("to")).toBe(indiaDay(0));
    expect(last?.get("cohort")).toBe(cohort);
    expect(last?.get("model")).toBe("Qwen3.8-27B-FP8");
  });

  it("writes_csv_with_quoted_fields", () => {
    const csv = toCsv(
      [
        { header: "Lab", value: (row: { title: string; starts: number | null }) => row.title },
        { header: "Starts", value: (row) => row.starts },
      ],
      [
        { title: 'Tensors, "the basics"', starts: 4 },
        { title: "Plain", starts: null },
      ],
    );
    expect(csv).toBe('Lab,Starts\n"Tensors, ""the basics""",4\nPlain,\n');
  });
});

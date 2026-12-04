import { screen, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import { failApi, holdApi, serveApi } from "../../mocks/handlers";
import { r0AdminNav, r0FacultyNav, r0StudentNav } from "../../mocks/navigation";
import { aidaptivCapacity, gpuBoard, historyBoard } from "../../mocks/r0";
import { server } from "../../mocks/server";
import { renderStudio } from "../../test/renderStudio";
import { plugins } from "..";
import {
  historyQuery,
  type AlertBoard,
  type AlertCard,
  type GpuBoard,
  type ServingBoard,
  type WorkloadBoard,
} from "./api";

const path = "/admin/monitoring";
const unplugged =
  "the metrics service could not be reached (connection refused); panels show no data until it answers";

const hotGpu: AlertCard = {
  id: "0193a3c2-7f00-7000-8000-00000000a1e7",
  rule: "gpu_temperature",
  subject: "worker-1 GPU 0",
  threshold: 82,
  latest_value: 86.5,
  peak_value: 88,
  fired_at: "2026-12-01T09:00:00Z",
  last_seen_at: "2026-12-01T09:05:00Z",
  acknowledged_at: null,
};

const firing: AlertBoard = { checked_at: "2026-12-01T09:05:00Z", alerts: [hotGpu] };

const unpluggedGpus: GpuBoard = {
  ...gpuBoard,
  problem: unplugged,
  gpus: gpuBoard.gpus.map((gpu) => ({
    ...gpu,
    memory_used_bytes: null,
    utilisation_percent: null,
    temperature_celsius: null,
    power_watts: null,
  })),
};

const unpluggedServing: ServingBoard = {
  problem: unplugged,
  models: [
    {
      model: "reva-student-chat",
      tier: "student",
      first_token_p95_seconds: null,
      requests_running: null,
      requests_waiting: null,
    },
  ],
};

const booked: WorkloadBoard = {
  problem: null,
  workloads: [
    {
      node: "worker-1",
      namespace: "reva-inference",
      name: "booking-b-0193",
      booking: "b-0193",
      user: "u-0042",
      phase: "running",
      failure: null,
      gpu_resource: "nvidia.com/mig-2g.48gb",
      gpu_count: 1,
    },
  ],
};

function panel(name: string) {
  return screen.findByRole("region", { name });
}

describe("gpu history", () => {
  it("draws_utilisation_over_memory_with_temperature_and_power_sparklines_per_unit", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const history = await panel("GPU history");
    const cards = await within(history).findAllByRole("article");
    expect(cards.map((card) => card.getAttribute("aria-label"))).toEqual([
      "worker-2 · GPU 0 history",
      "worker-2 · GPU 1 history",
      "worker-1 · GPU 0 · MIG 1 history",
      "worker-1 · GPU 0 · MIG 2 history",
      "worker-1 · GPU 1 · MIG 1 history",
      "worker-1 · GPU 1 · MIG 2 history",
    ]);
    const first = screen.getByRole("article", { name: "worker-2 · GPU 0 history" });
    const charts = within(first).getAllByRole("img");
    expect(charts.map((chart) => chart.getAttribute("aria-label")?.split(". ")[0])).toEqual([
      "Utilisation over memory used on worker-2 · GPU 0",
      "Temperature of worker-2 · GPU 0",
      "Power of worker-2 · GPU 0",
    ]);
    expect(charts[0]).toHaveAccessibleName(/Utilisation: minimum \d+%, maximum \d+%, latest \d+%/);
    expect(charts[0]).toHaveAccessibleName(/Memory used: minimum [\d.]+ GiB, maximum/);
  });

  it("labels_a_gap_as_no_data_and_a_unit_without_series_as_no_data", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const first = await screen.findByRole("article", { name: "worker-2 · GPU 0 history" });
    expect(within(first).getAllByText("no data")).toHaveLength(1);
    const missing = screen.getByRole("article", { name: "worker-1 · GPU 1 · MIG 2 history" });
    expect(within(missing).getAllByRole("img")[0]).toHaveAccessibleName(
      /Memory used: no data. Utilisation: no data/,
    );
    expect(within(missing).getAllByText("No data")).toHaveLength(2);
  });

  it("summarises_the_fleet_in_four_figures", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const history = await panel("GPU history");
    await within(history).findAllByRole("article");
    for (const label of [
      "Fleet utilisation",
      "Peak temperature",
      "Total power",
      "Memory in use",
    ]) {
      const figure = within(history).getByText(label).parentElement;
      expect(figure).not.toHaveTextContent("No data");
    }
    expect(within(history).getByText("Average over the last hour")).toBeInTheDocument();
  });

  it("switches_the_range_with_a_click_and_with_the_arrow_keys", async () => {
    const asked: (string | null)[] = [];
    server.events.on("request:start", ({ request }) => {
      const url = new URL(request.url);
      if (url.pathname.endsWith("/api/monitoring/history")) {
        asked.push(url.searchParams.get("range"));
      }
    });
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path });

    const history = await panel("GPU history");
    const ranges = within(history).getByRole("group", { name: "Time range" });
    expect(within(ranges).getAllByRole("radio").map((radio) => radio.getAttribute("value"))).toEqual(
      ["1h", "6h", "24h", "7d"],
    );
    expect(within(ranges).getByRole("radio", { name: "1h" })).toBeChecked();

    await user.click(within(ranges).getByRole("radio", { name: "6h" }));
    expect(await within(history).findByText("Average over the last 6 hours")).toBeInTheDocument();
    expect(within(ranges).getByRole("radio", { name: "6h" })).toBeChecked();

    await user.keyboard("{ArrowRight}");
    expect(await within(history).findByText("Average over the last 24 hours")).toBeInTheDocument();
    expect(within(ranges).getByRole("radio", { name: "24h" })).toHaveFocus();

    expect(asked).toEqual(["1h", "6h", "24h"]);
    server.events.removeAllListeners();
  });

  it("explains_when_the_history_cannot_be_read", async () => {
    server.use(
      serveApi("/api/monitoring/history", { ...historyBoard("1h"), problem: unplugged, units: [] }),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    const history = await panel("GPU history");
    expect(await within(history).findByText(/no history/)).toBeInTheDocument();
  });

  it("asks_for_fresh_history_every_30_seconds", () => {
    expect(historyQuery("1h").refetchInterval).toBe(30_000);
  });
});

describe("gpu monitoring", () => {
  it("shows_a_card_per_gpu_with_its_four_readings", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const first = await panel("worker-2 · GPU 0");
    expect(within(first).getByText("20.0 GiB")).toBeInTheDocument();
    expect(within(first).getByText("87%")).toBeInTheDocument();
    expect(within(first).getByRole("meter", { name: "Utilisation" })).toHaveAttribute("value", "87");
    expect(within(first).getByText("64 °C")).toBeInTheDocument();
    expect(within(first).getByText("281 W")).toBeInTheDocument();
    expect(screen.getAllByRole("region", { name: /GPU \d$/ })).toHaveLength(4);
  });

  it("lists_the_mig_slices_inside_their_gpu_card", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const card = await panel("worker-1 · GPU 0");
    expect(
      within(card)
        .getAllByRole("region")
        .map((slice) => slice.getAttribute("aria-label")),
    ).toEqual(["MIG 1", "MIG 2"]);
  });

  it("shows_no_data_for_a_missing_series", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const card = await panel("worker-1 · GPU 1");
    const mig = within(card).getByRole("region", { name: "MIG 2" });
    expect(within(mig).getAllByText("No data")).toHaveLength(4);
    expect(within(mig).queryByRole("meter")).not.toBeInTheDocument();
  });

  it("shows_no_data_on_every_panel_when_the_metrics_service_is_unplugged", async () => {
    server.use(
      serveApi("/api/monitoring/gpus", unpluggedGpus),
      serveApi("/api/monitoring/serving", unpluggedServing),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    const first = await panel("worker-2 · GPU 0");
    expect(within(first).getAllByText("No data")).toHaveLength(4);
    expect(within(first).queryByText("0%")).not.toBeInTheDocument();
    const serving = await panel("Model serving latency and queue");
    const row = await within(serving).findByRole("row", { name: /reva-student-chat/ });
    expect(within(row).getAllByText("No data")).toHaveLength(3);
    expect(
      screen.getAllByText(/The metrics service could not be reached \(connection refused\)/),
    ).toHaveLength(2);
  });

  it("names_the_booking_and_person_behind_each_workload", async () => {
    server.use(serveApi("/api/monitoring/workloads", booked));
    renderStudio({ plugins, nav: r0AdminNav, path });

    const workloads = await panel("Workloads on the GPUs");
    const row = await within(workloads).findByRole("row", { name: /b-0193/ });
    expect(within(row).getByText("worker-1")).toBeInTheDocument();
    expect(within(row).getByText("1 × nvidia.com/mig-2g.48gb")).toBeInTheDocument();
    expect(within(row).getByText("u-0042")).toBeInTheDocument();
    expect(within(row).getByText("Running")).toBeInTheDocument();
  });

  it("explains_why_workloads_cannot_be_listed", async () => {
    server.use(
      serveApi("/api/monitoring/workloads", {
        problem:
          "Workload placement needs the cluster connection from the [compute] section of studio.toml, and this server has no [compute] section.",
        workloads: [],
      }),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    const workloads = await panel("Workloads on the GPUs");
    expect(
      await within(workloads).findByText(/needs the cluster connection/),
    ).toBeInTheDocument();
    expect(within(workloads).queryByRole("table")).not.toBeInTheDocument();
  });

  it("shows_latency_and_queue_depth_per_model", async () => {
    server.use(
      serveApi("/api/monitoring/serving", {
        problem: null,
        models: [{ ...unpluggedServing.models[0], first_token_p95_seconds: 4.2, requests_waiting: 7 }],
      }),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    const serving = await panel("Model serving latency and queue");
    const row = await within(serving).findByRole("row", { name: /reva-student-chat/ });
    expect(within(row).getByText("4.2 s")).toBeInTheDocument();
    expect(within(row).getByText("7")).toBeInTheDocument();
    expect(within(row).getByText("No data")).toBeInTheDocument();
  });

  it("says_no_alerts_are_firing_and_when_rules_were_checked", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const alerts = await panel("Firing alerts");
    expect(await within(alerts).findByText("No alerts are firing.")).toBeInTheDocument();
    expect(within(alerts).getByText(/have not been checked yet/)).toBeInTheDocument();
  });

  it("acknowledges_a_firing_alert_and_shows_it_as_acknowledged", async () => {
    let board = firing;
    let acknowledged = "";
    server.use(
      http.get("*/api/monitoring/alerts", () => HttpResponse.json(board)),
      http.post("*/api/monitoring/alerts/:id/acknowledge", ({ params }) => {
        acknowledged = String(params.id);
        const card = { ...hotGpu, acknowledged_at: "2026-12-01T09:06:00Z" };
        board = { ...firing, alerts: [card] };
        return HttpResponse.json(card);
      }),
    );
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path });

    const alerts = await panel("Firing alerts");
    expect(await within(alerts).findByText("87 °C now, peak 88 °C, limit 82 °C.")).toBeInTheDocument();
    expect(within(alerts).getByText("Firing")).toBeInTheDocument();
    await user.click(
      within(alerts).getByRole("button", {
        name: "Acknowledge GPU temperature on worker-1 GPU 0",
      }),
    );

    expect(await within(alerts).findByText("Acknowledged")).toBeInTheDocument();
    expect(acknowledged).toBe(hotGpu.id);
    expect(
      await screen.findByText("Acknowledged GPU temperature on worker-1 GPU 0."),
    ).toBeInTheDocument();
    expect(within(alerts).queryByRole("button", { name: /Acknowledge/ })).not.toBeInTheDocument();
  });

  it("says_why_an_acknowledgement_was_refused", async () => {
    server.use(
      serveApi("/api/monitoring/alerts", firing),
      failApi(
        `/api/monitoring/alerts/${hotGpu.id}/acknowledge`,
        409,
        "This alert has already cleared, so there is nothing to acknowledge.",
        "post",
      ),
    );
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path });

    const alerts = await panel("Firing alerts");
    await user.click(await within(alerts).findByRole("button", { name: /Acknowledge/ }));

    expect(
      await screen.findByText("This alert has already cleared, so there is nothing to acknowledge."),
    ).toBeInTheDocument();
  });

  it("shows_loading_while_the_metrics_are_read", async () => {
    server.use(holdApi("/api/monitoring/gpus"));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await screen.findByText("Reading the GPU metrics")).toBeInTheDocument();
  });

  it("says_how_to_add_gpus_when_none_are_watched", async () => {
    server.use(
      serveApi("/api/monitoring/gpus", { read_at: "2026-12-01T09:00:00Z", problem: null, gpus: [] }),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(
      await screen.findByRole("heading", { name: "No GPUs are being watched" }),
    ).toBeInTheDocument();
  });

  it("offers_retry_when_the_gpu_board_cannot_be_loaded", async () => {
    server.use(failApi("/api/monitoring/gpus", 503, "The studio server is restarting."));
    renderStudio({ plugins, nav: r0AdminNav, path });

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("The studio server is restarting.");
    expect(within(alert).getByRole("button", { name: "Try again" })).toBeInTheDocument();
  });

  it.each([
    ["student", r0StudentNav],
    ["faculty", r0FacultyNav],
  ])("denies_a_%s_without_asking_for_the_metrics", async (_, nav) => {
    let asked = false;
    server.events.on("request:start", ({ request }) => {
      asked ||= request.url.includes("/api/monitoring/");
    });
    renderStudio({ plugins, nav, path });

    expect(
      await screen.findByRole("heading", { name: "You do not have access to this page" }),
    ).toBeInTheDocument();
    expect(asked).toBe(false);
    server.events.removeAllListeners();
  });

  it("shows_denied_when_the_server_refuses", async () => {
    server.use(failApi("/api/monitoring/gpus", 403, "monitoring.view is required"));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(
      await screen.findByRole("heading", { name: "You do not have access to this page" }),
    ).toBeInTheDocument();
  });
});

describe("aidaptiv capacity", () => {
  const me = {
    id: "0190c4a2-3333-7000-8000-000000000001",
    display_name: "Meera Iyer",
    roles: ["Admin"],
    permissions: ["shell.navigate", "clusterops.read"],
    everywhere: ["shell.navigate", "clusterops.read"],
    labs: [],
    batches: [],
  };

  it("shows_free_aidaptiv_sessions_to_people_who_can_read_the_cluster", async () => {
    server.use(serveApi("/api/auth/me", me));
    renderStudio({ plugins, nav: r0AdminNav, path });

    const card = await panel("aiDAPTIV fine-tuning capacity");
    expect(await within(card).findByText("3 of 4")).toBeInTheDocument();
    expect(within(card).getByText("0 of 4 free")).toBeInTheDocument();
    expect(within(card).getByText("Model 1, bookings 1, aiDAPTIV 1")).toBeInTheDocument();
    expect(within(card).getByText("41% used")).toBeInTheDocument();
    expect(within(card).getByRole("link", { name: "See who holds each session" })).toHaveAttribute(
      "href",
      "/clusterops/sessions",
    );
  });

  it("says_not_reported_when_no_offload_drive_reports_its_space", async () => {
    server.use(
      serveApi("/api/auth/me", me),
      serveApi("/api/clusterops/sessions/capacity", {
        ...aidaptivCapacity,
        drives: [{ claim: "finetune-offload-slot-1", used_bytes: null, capacity_bytes: null }],
      }),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    const card = await panel("aiDAPTIV fine-tuning capacity");
    expect(await within(card).findByText("Not reported")).toBeInTheDocument();
  });

  it("is_hidden_from_people_who_cannot_read_the_cluster", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await panel("GPU history")).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "aiDAPTIV fine-tuning capacity" })).not.toBeInTheDocument();
  });
});

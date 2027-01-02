import { screen, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import { failApi, holdApi, serveApi } from "../../mocks/handlers";
import { r0AdminNav, r0FacultyNav, r0StudentNav } from "../../mocks/navigation";
import { aidaptivCapacity, historyBoard, overview } from "../../mocks/r0";
import { server } from "../../mocks/server";
import { renderStudio } from "../../test/renderStudio";
import { plugins } from "..";
import {
  historyQuery,
  type AlertBoard,
  type AlertCard,
  type MonitoringOverview,
  type ServingBoard,
  type ServingCard,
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

const firing: AlertBoard = { checked_at: "2026-12-01T09:05:00Z", alerts: [hotGpu], cluster: [], cluster_problem: null };

const unpluggedOverview: MonitoringOverview = {
  ...overview,
  problem: unplugged,
  summary: {
    ...overview.summary,
    gpu_memory_used_bytes: null,
    gpu_memory_total_bytes: null,
    gpu_node_memory_used_bytes: null,
    gpu_node_memory_total_bytes: null,
    cpu_busy_percent: null,
  },
  devices: overview.devices.map((device) => ({
    ...device,
    memory_used_bytes: null,
    memory_reserved_bytes: null,
    memory_total_bytes: null,
    activity_percent: null,
    temperature_celsius: null,
    power_watts: null,
    use: "unknown",
    use_label: "Not known: no memory reading",
    pods: [],
  })),
  nodes: [],
  notes: [],
  serving_collected: true,
};

const unpluggedServing: ServingBoard = {
  problem: unplugged,
  models: [
    {
      model: "reva-student-chat",
      tier: "student",
      first_token_p50_seconds: null,
      first_token_p95_seconds: null,
      request_p95_seconds: null,
      requests_running: null,
      requests_waiting: null,
      tokens_per_second: null,
    },
  ],
};

const busyModel: ServingCard = {
  model: "reva-student-chat",
  tier: "student",
  first_token_p50_seconds: 0.6,
  first_token_p95_seconds: 4.2,
  request_p95_seconds: 21.5,
  requests_running: 3,
  requests_waiting: 0,
  tokens_per_second: 412,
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

    const history = await panel("History");
    const cards = await within(history).findAllByRole("article");
    expect(cards.map((card) => card.getAttribute("aria-label"))).toEqual([
      "Cluster history",
      "worker-2, GPU 0 history",
      "worker-2, GPU 1 history",
      "worker-1, GPU 0, MIG 1 history",
      "worker-1, GPU 0, MIG 2 history",
      "worker-1, GPU 1, MIG 1 history",
      "worker-1, GPU 1, MIG 2 history",
    ]);
    const first = screen.getByRole("article", { name: "worker-2, GPU 0 history" });
    const charts = within(first).getAllByRole("img");
    expect(charts.map((chart) => chart.getAttribute("aria-label")?.split(". ")[0])).toEqual([
      "Activity over memory used on worker-2, GPU 0",
      "Temperature of worker-2, GPU 0",
      "Power of worker-2, GPU 0",
    ]);
    expect(charts[0]).toHaveAccessibleName(/Activity: minimum \d+%, maximum \d+%, latest \d+%/);
    expect(charts[0]).toHaveAccessibleName(/Memory used: minimum [\d.]+ GiB, maximum/);
  });

  it("labels_a_gap_as_no_data_and_a_unit_without_series_as_no_data", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const first = await screen.findByRole("article", { name: "worker-2, GPU 0 history" });
    expect(within(first).getAllByText("no data")).toHaveLength(1);
    const missing = screen.getByRole("article", { name: "worker-1, GPU 1, MIG 2 history" });
    expect(within(missing).getAllByRole("img")[0]).toHaveAccessibleName(
      /Memory used: no data. Activity: no data/,
    );
    expect(within(missing).getAllByText("No data")).toHaveLength(2);
  });

  it("summarises_the_fleet_in_four_figures", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const history = await panel("History");
    await within(history).findAllByRole("article");
    for (const label of [
      "Average activity",
      "Peak temperature",
      "Total power",
      "GPU memory now",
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

    const history = await panel("History");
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

    const history = await panel("History");
    expect(await within(history).findByText(/no history/)).toBeInTheDocument();
  });

  it("charts_the_share_of_gpu_memory_in_use_and_cpu_for_the_whole_cluster", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const cluster = await screen.findByRole("article", { name: "Cluster history" });
    const charts = within(cluster).getAllByRole("img");
    expect(charts[0]).toHaveAccessibleName(/GPU memory in use: minimum 7\d%, maximum 7\d%/);
    expect(charts[0]).toHaveAccessibleName(/CPU busy: minimum 3\d%/);
    expect(charts[1]).toHaveAccessibleName(/GPU memory in use of the cluster/);
  });

  it("asks_for_fresh_history_every_30_seconds", () => {
    expect(historyQuery("1h").refetchInterval).toBe(30_000);
  });
});

describe("cluster at a glance", () => {
  it("shows_gpu_memory_host_memory_units_in_use_and_cpu", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const summary = await panel("Cluster at a glance");
    expect(await within(summary).findByText(/^271\.0 of 382\.0 GiB, including memory reserved by model servers$/)).toBeInTheDocument();
    expect(within(summary).getByRole("meter", { name: "GPU memory in use" })).toHaveAttribute(
      "value",
      String(271 * 1024 ** 3),
    );
    expect(within(summary).getByText(/^324\.0 of 1024\.0 GiB/)).toBeInTheDocument();
    expect(within(summary).getByText("4 of 6")).toBeInTheDocument();
    expect(within(summary).getByText("2 are free")).toBeInTheDocument();
    expect(within(summary).getByText("38%")).toBeInTheDocument();
  });

  it("explains_why_serving_metrics_are_missing", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const summary = await panel("Cluster at a glance");
    const notes = await within(summary).findByRole("list", { name: "Missing data" });
    expect(notes).toHaveTextContent(/inference pods are not scraped by Prometheus/);
    const serving = await panel("Model serving latency and queue");
    expect(
      await within(serving).findByText(/inference pods are not scraped by Prometheus/),
    ).toBeInTheDocument();
  });

  it("shows_no_data_instead_of_zeros_when_the_metrics_service_is_unplugged", async () => {
    server.use(
      serveApi("/api/monitoring/overview", unpluggedOverview),
      serveApi("/api/monitoring/serving", unpluggedServing),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    const summary = await panel("Cluster at a glance");
    expect(await within(summary).findAllByText("No data")).toHaveLength(3);
    expect(within(summary).queryByRole("meter", { name: "GPU memory in use" })).not.toBeInTheDocument();
    const first = screen.getByRole("row", { name: /^worker-2, GPU 0/ });
    expect(within(first).getAllByText("No data")).toHaveLength(3);
    expect(within(first).queryByText("0%")).not.toBeInTheDocument();
    const serving = await panel("Model serving latency and queue");
    const row = await within(serving).findByRole("row", { name: /reva-student-chat/ });
    expect(within(row).getAllByText("No data")).toHaveLength(6);
    expect(
      screen.getAllByText(/The metrics service could not be reached \(connection refused\)/),
    ).toHaveLength(2);
  });

  it("shows_loading_while_the_metrics_are_read", async () => {
    server.use(holdApi("/api/monitoring/overview"));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await screen.findByText("Reading the cluster metrics")).toBeInTheDocument();
  });

  it("offers_retry_when_the_overview_cannot_be_loaded", async () => {
    server.use(failApi("/api/monitoring/overview", 503, "The studio server is restarting."));
    renderStudio({ plugins, nav: r0AdminNav, path });

    const summary = await panel("Cluster at a glance");
    const alert = await within(summary).findByRole("alert");
    expect(alert).toHaveTextContent("The studio server is restarting.");
    expect(within(alert).getByRole("button", { name: "Try again" })).toBeInTheDocument();
  });
});

describe("gpu units", () => {
  const unit = (name: RegExp) => screen.findByRole("row", { name });

  it("shows_a_row_per_unit_with_status_memory_of_total_activity_and_health", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const units = await panel("GPUs and GPU shares");
    const rows = (await within(units).findAllByRole("row")).slice(1);
    expect(rows.map((row) => within(row).getAllByRole("cell")[0]?.firstChild?.firstChild?.textContent)).toEqual([
      "worker-1, GPU 0, MIG 1",
      "worker-1, GPU 0, MIG 2",
      "worker-1, GPU 1, MIG 1",
      "worker-1, GPU 1, MIG 2",
      "worker-2, GPU 0",
      "worker-2, GPU 1",
    ]);
    const whole = await unit(/^worker-2, GPU 0/);
    expect(within(whole).getByText("85.5 of 95.0 GiB")).toBeInTheDocument();
    expect(within(whole).getByRole("meter", { name: "Memory" })).toBeInTheDocument();
    expect(within(whole).getByText("41%")).toBeInTheDocument();
    expect(within(whole).getByText("OK, 61 °C")).toBeInTheDocument();
    expect(within(whole).getByText(/Whole GPU, NVIDIA RTX PRO 6000/)).toBeInTheDocument();
  });

  it("warns_when_a_gpu_is_too_hot", async () => {
    server.use(
      serveApi("/api/monitoring/overview", {
        ...overview,
        devices: overview.devices.map((device) => ({ ...device, temperature_celsius: 91 })),
      }),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(within(await unit(/^worker-2, GPU 0/)).getByText("Too hot, 91 °C")).toBeInTheDocument();
  });

  it("says_who_uses_each_unit_in_plain_words", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const chat = await unit(/^worker-1, GPU 0, MIG 1/);
    expect(within(chat).getByText("Student chat model (Llama-3.2-1B)")).toBeInTheDocument();
    expect(within(chat).getByText("Serving")).toBeInTheDocument();
    expect(within(chat).getByText(/GPU share \(48 GB\)/)).toBeInTheDocument();
    const free = await unit(/^worker-1, GPU 0, MIG 2/);
    expect(within(free).getByText("Free")).toBeInTheDocument();
    expect(within(free).getByText("Nothing")).toBeInTheDocument();
    expect(within(free).getByText(/R2, GPU share \(48 GB\)/)).toBeInTheDocument();
  });

  it("warns_that_reserved_memory_is_not_load_on_an_idle_model_server", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const idle = await unit(/^worker-1, GPU 0, MIG 1/);
    expect(within(idle).getByText(/reserves most of this memory when it starts/)).toBeInTheDocument();
    const busy = await unit(/^worker-2, GPU 0/);
    expect(within(busy).queryByText(/reserves most of this memory/)).not.toBeInTheDocument();
  });

  it("shows_no_data_for_a_unit_without_series", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const missing = await unit(/^worker-1, GPU 1, MIG 2/);
    expect(within(missing).getAllByText("No data")).toHaveLength(3);
    expect(within(missing).queryByRole("meter")).not.toBeInTheDocument();
  });

  it("says_where_gpus_come_from_when_none_are_found", async () => {
    server.use(serveApi("/api/monitoring/overview", { ...overview, devices: [] }));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(
      await screen.findByRole("heading", { name: "No GPUs were found" }),
    ).toBeInTheDocument();
  });
});

describe("nodes", () => {
  it("lists_memory_cpu_and_the_largest_pods_with_gpu_nodes_first", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const nodes = await panel("Nodes");
    const rows = await within(nodes).findAllByRole("row");
    expect(rows.slice(1).map((row) => within(row).getAllByRole("cell")[0]?.textContent)).toEqual([
      "worker-1",
      "worker-2",
      "cp-1",
    ]);
    const worker = within(nodes).getByRole("row", { name: /worker-2/ });
    expect(within(worker).getByText("212.0 of 512.0 GiB")).toBeInTheDocument();
    expect(within(worker).getByText("55% of 128 CPUs")).toBeInTheDocument();
    expect(within(worker).getByText("reva-inference/researcher-llm-6c4f2-p8w1m")).toBeInTheDocument();
    expect(within(worker).getByText("40.0 GiB")).toBeInTheDocument();
  });
});

describe("workloads, serving and alerts", () => {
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
          "Workload placement needs the cluster connection, which is not set up in the server configuration file (ask IT to change it).",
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

  it("shows_each_model_queue_latency_and_speed_in_plain_words", async () => {
    server.use(
      serveApi("/api/monitoring/overview", { ...overview, notes: [], serving_collected: true }),
      serveApi("/api/monitoring/serving", { problem: null, models: [busyModel] }),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    const serving = await panel("Model serving latency and queue");
    const row = await within(serving).findByRole("row", { name: /reva-student-chat/ });
    const table = within(serving).getByRole("table");
    const cell = (header: string) => {
      const position = within(table)
        .getAllByRole("columnheader")
        .findIndex((column) => column.textContent === header);
      return within(row).getAllByRole("cell")[position];
    };
    expect(cell("Being answered now")).toHaveTextContent("3");
    expect(cell("Waiting")).toHaveTextContent("0");
    expect(cell("Time to first word, typical (p50)")).toHaveTextContent("0.6 s");
    expect(cell("Time to first word, slow (p95)")).toHaveTextContent("4.2 s");
    expect(cell("Whole answer, slow (p95)")).toHaveTextContent("21.5 s");
    expect(cell("Speed")).toHaveTextContent("412 tokens/s");
    expect(within(serving).queryByText(/not collected yet/)).not.toBeInTheDocument();
    const summary = await panel("Cluster at a glance");
    expect(within(summary).queryByText(/Waiting for a model to answer/)).not.toBeInTheDocument();
  });

  it("keeps_the_not_collected_notice_while_the_readings_have_no_data", async () => {
    server.use(
      serveApi("/api/monitoring/serving", { problem: null, models: unpluggedServing.models }),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    const serving = await panel("Model serving latency and queue");
    const row = await within(serving).findByRole("row", { name: /reva-student-chat/ });
    expect(within(row).getAllByText("No data")).toHaveLength(6);
    expect(
      within(serving).getByText(/Serving metrics are not collected yet/),
    ).toBeInTheDocument();
    const summary = await panel("Cluster at a glance");
    expect(within(summary).queryByText(/Waiting for a model to answer/)).not.toBeInTheDocument();
  });

  it("says_at_the_top_when_requests_are_waiting", async () => {
    server.use(
      serveApi("/api/monitoring/serving", {
        problem: null,
        models: [
          { ...busyModel, requests_waiting: 7 },
          { ...busyModel, model: "reva-research-chat", tier: "researcher", requests_waiting: 1 },
          { ...busyModel, model: "reva-idle-chat", requests_waiting: 0 },
        ],
      }),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    const summary = await panel("Cluster at a glance");
    expect(
      await within(summary).findByText(
        "Waiting for a model to answer: 7 requests for reva-student-chat, 1 request for reva-research-chat.",
      ),
    ).toBeInTheDocument();
    const serving = await panel("Model serving latency and queue");
    const row = await within(serving).findByRole("row", { name: /reva-student-chat/ });
    expect(within(row).getByText("7")).toBeInTheDocument();
  });

  it("says_no_alerts_are_firing_and_when_rules_were_checked", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const alerts = await panel("Firing alerts");
    expect(await within(alerts).findByText("No alerts are firing.")).toBeInTheDocument();
    expect(within(alerts).getByText(/have not been checked yet/)).toBeInTheDocument();
  });

  it("lists_the_cluster_alerts_and_sums_every_warning_above_the_page", async () => {
    server.use(
      serveApi("/api/monitoring/alerts", {
        ...firing,
        cluster: [
          {
            name: "KubePodCrashLooping",
            severity: "critical",
            summary: "A pod keeps restarting.",
            since: "2026-12-01T08:40:00Z",
          },
        ],
        cluster_problem: null,
      }),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(
      await screen.findByText("2 warnings: GPU temperature on worker-1 GPU 0 and 1 more"),
    ).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Open alerts" })).toHaveAttribute("href", "#alerts");
    const cluster = await screen.findByRole("list", { name: "Cluster alerts" });
    expect(within(cluster).getByText("A pod keeps restarting.")).toBeInTheDocument();
    expect(within(cluster).getByText("Firing, critical")).toBeInTheDocument();
    expect(within(cluster).getByText(/Cluster rule KubePodCrashLooping/)).toBeInTheDocument();
  });

  it("says_when_the_cluster_alerts_could_not_be_read", async () => {
    server.use(
      serveApi("/api/monitoring/alerts", {
        checked_at: null,
        alerts: [],
        cluster: [],
        cluster_problem: "The cluster's own alerts could not be read, so only the studio's alerts are listed.",
      }),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    const alerts = await panel("Firing alerts");
    expect(await within(alerts).findByText(/cluster's own alerts could not be read/)).toBeInTheDocument();
    expect(screen.queryByText(/warnings?:/)).not.toBeInTheDocument();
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
    server.use(failApi("/api/monitoring/overview", 403, "monitoring.view is required"));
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

    expect(await panel("History")).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "aiDAPTIV fine-tuning capacity" })).not.toBeInTheDocument();
  });
});

import { screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { failApi, holdApi, serveApi } from "../../mocks/handlers";
import { r0AdminNav, r0FacultyNav, r0StudentNav } from "../../mocks/navigation";
import { server } from "../../mocks/server";
import { renderStudio } from "../../test/renderStudio";
import { plugins } from "..";

const path = "/admin/monitoring";

describe("gpu monitoring", () => {
  it("shows_a_card_per_gpu_with_its_four_readings", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const first = await screen.findByRole("region", {
      name: "worker-2 · GPU 0",
    });
    expect(within(first).getByText("20.0 GiB")).toBeInTheDocument();
    expect(within(first).getByText("87%")).toBeInTheDocument();
    expect(
      within(first).getByRole("meter", { name: "Utilisation" }),
    ).toHaveAttribute("value", "87");
    expect(within(first).getByText("64 °C")).toBeInTheDocument();
    expect(within(first).getByText("281 W")).toBeInTheDocument();
    expect(screen.getAllByRole("region", { name: /GPU \d$/ })).toHaveLength(4);
  });

  it("lists_the_mig_slices_inside_their_gpu_card", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const card = await screen.findByRole("region", {
      name: "worker-1 · GPU 0",
    });
    expect(
      within(card)
        .getAllByRole("region")
        .map((slice) => slice.getAttribute("aria-label")),
    ).toEqual(["MIG 1", "MIG 2"]);
  });

  it("shows_no_data_for_a_missing_series", async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const card = await screen.findByRole("region", {
      name: "worker-1 · GPU 1",
    });
    const mig = within(card).getByRole("region", { name: "MIG 2" });
    expect(within(mig).getAllByText("No data")).toHaveLength(4);
    expect(within(mig).queryByRole("meter")).not.toBeInTheDocument();
  });

  it("shows_loading_while_the_metrics_are_read", async () => {
    server.use(holdApi("/api/monitoring/gpus"));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(
      await screen.findByText("Reading the GPU metrics"),
    ).toBeInTheDocument();
  });

  it("says_how_to_add_gpus_when_none_are_watched", async () => {
    server.use(
      serveApi("/api/monitoring/gpus", {
        read_at: "2026-12-01T09:00:00Z",
        gpus: [],
      }),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(
      await screen.findByRole("heading", { name: "No GPUs are being watched" }),
    ).toBeInTheDocument();
  });

  it("offers_retry_when_prometheus_cannot_be_reached", async () => {
    server.use(
      failApi("/api/monitoring/gpus", 503, "Prometheus did not answer."),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Prometheus did not answer.");
    expect(
      within(alert).getByRole("button", { name: "Try again" }),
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
      await screen.findByRole("heading", {
        name: "You do not have access to this page",
      }),
    ).toBeInTheDocument();
    expect(asked).toBe(false);
    server.events.removeAllListeners();
  });

  it("shows_denied_when_the_server_refuses", async () => {
    server.use(
      failApi("/api/monitoring/gpus", 403, "monitoring.view is required"),
    );
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(
      await screen.findByRole("heading", {
        name: "You do not have access to this page",
      }),
    ).toBeInTheDocument();
  });
});

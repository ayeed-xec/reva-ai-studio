import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { AreaChart, type ChartLayer } from "./AreaChart";
import { runsOf, smoothPath, summarise, type Sample } from "./chartGeometry";

const percent = (value: number) => `${value.toFixed(0)}%`;
const clock = (at: number) => `t${String(at)}`;

const withGap: Sample[] = [
  [0, 10],
  [10, 30],
  [20, 20],
  [30, null],
  [60, 80],
  [70, 60],
  [80, 40],
];

function layer(series: readonly Sample[]): ChartLayer {
  return {
    name: "Utilisation",
    series,
    tone: "brand",
    format: percent,
    domain: [0, 100],
  };
}

function point(surface: Element, clientX: number) {
  fireEvent(surface, new MouseEvent("pointermove", { clientX, bubbles: true }));
}

function chart(series: readonly Sample[], compact = false) {
  return render(
    <AreaChart
      label="Utilisation on worker-2 GPU 0"
      layers={[layer(series)]}
      start={0}
      end={80}
      formatTime={clock}
      compact={compact}
    />,
  );
}

describe("area chart", () => {
  it("describes_the_series_as_an_image_with_min_max_and_latest", () => {
    chart(withGap);

    expect(screen.getByRole("img")).toHaveAccessibleName(
      "Utilisation on worker-2 GPU 0. Utilisation: minimum 10%, maximum 80%, latest 40%, 1 gap with no data",
    );
  });

  it("draws_a_line_and_a_filled_area_for_each_stretch_of_data", () => {
    const { container } = chart(withGap);

    expect(container.querySelectorAll('path[fill="none"]')).toHaveLength(2);
    expect(container.querySelectorAll('path[fill^="url(#"]')).toHaveLength(2);
    expect(container.querySelectorAll("linearGradient")).toHaveLength(1);
  });

  it("labels_a_break_in_the_data_instead_of_drawing_through_it", () => {
    chart(withGap);

    expect(screen.getByText("no data")).toBeInTheDocument();
  });

  it("says_no_data_for_a_series_with_nothing_measured", () => {
    chart([]);

    expect(screen.getByRole("img")).toHaveAccessibleName(
      "Utilisation on worker-2 GPU 0. Utilisation: no data",
    );
    expect(screen.getByText("no data")).toBeInTheDocument();
  });

  it("shows_a_crosshair_and_the_value_under_the_pointer", () => {
    const { container } = chart(withGap);
    const surface = container.querySelector('rect[fill="transparent"]');
    if (surface === null) {
      throw new Error("the chart has no pointer surface");
    }
    surface.getBoundingClientRect = () => new DOMRect(0, 0, 532, 168);

    point(surface, 133);

    expect(screen.getByText("t20")).toBeInTheDocument();
    expect(screen.getByText("Utilisation 20%")).toBeInTheDocument();
    fireEvent.pointerLeave(surface);
    expect(screen.queryByText("Utilisation 20%")).not.toBeInTheDocument();
  });

  it("shows_no_data_in_the_tooltip_over_a_gap", () => {
    const { container } = chart(withGap);
    const surface = container.querySelector('rect[fill="transparent"]');
    if (surface === null) {
      throw new Error("the chart has no pointer surface");
    }
    surface.getBoundingClientRect = () => new DOMRect(0, 0, 532, 168);

    point(surface, 266);

    expect(screen.getByText("Utilisation no data")).toBeInTheDocument();
  });

  it("keeps_a_compact_chart_free_of_axes_and_labels", () => {
    const { container } = chart(withGap, true);

    expect(container.querySelectorAll("text")).toHaveLength(0);
    expect(screen.getByRole("img")).toBeInTheDocument();
  });
});

describe("chart geometry", () => {
  it("splits_a_series_into_runs_at_each_gap", () => {
    expect(runsOf(withGap).map((run) => run.length)).toEqual([3, 3]);
  });

  it("summarises_only_measured_values", () => {
    expect(summarise(withGap)).toEqual({ min: 10, max: 80, latest: 40 });
    expect(summarise([[0, null]])).toBeNull();
  });

  it("keeps_a_smooth_curve_inside_the_range_of_its_points", () => {
    const path = smoothPath([
      [0, 100],
      [10, 10],
      [20, 10],
      [30, 100],
    ]);
    const heights = [
      ...path.matchAll(/C([\d.-]+),([\d.-]+),([\d.-]+),([\d.-]+)/g),
    ].flatMap((match) => [Number(match[2]), Number(match[4])]);

    expect(Math.min(...heights)).toBeGreaterThanOrEqual(10);
    expect(Math.max(...heights)).toBeLessThanOrEqual(100);
  });
});

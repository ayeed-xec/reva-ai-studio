import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { QueryStatus } from "../../shell/QueryStatus";
import { AreaChart, type ChartTone } from "../../ui/AreaChart";
import { measured, summarise, type Sample } from "../../ui/chartGeometry";
import { Panel } from "../../ui/Panel";
import { Segmented } from "../../ui/Segmented";
import {
  historyQuery,
  historyRanges,
  type ClusterSeries,
  type HistoryBoard,
  type HistoryRange,
  type UnitSeries,
} from "./api";
import { axisTime, celsius, deviceTitle, gibibytes, percent, reading, watts } from "./format";
import { ProblemNotice } from "./ProblemNotice";

const spans: Record<HistoryRange, string> = {
  "1h": "the last hour",
  "6h": "the last 6 hours",
  "24h": "the last 24 hours",
  "7d": "the last 7 days",
};

const swatches: Record<ChartTone, string> = {
  brand: "bg-brand",
  info: "bg-info",
  ok: "bg-ok",
  warn: "bg-warn",
  err: "bg-err",
};

const inks: Record<ChartTone, string> = {
  brand: "text-brand",
  info: "text-info",
  ok: "text-ok",
  warn: "text-warn",
  err: "text-err",
};

const unitTitle = deviceTitle;

function latestOf(series: readonly Sample[]) {
  return summarise(series)?.latest ?? null;
}

function sum(values: readonly number[]) {
  return values.length === 0 ? null : values.reduce((total, value) => total + value, 0);
}

function fleetFigures(units: readonly UnitSeries[], cluster: ClusterSeries) {
  const utilisation = units.flatMap((unit) => measured(unit.utilisation_percent));
  const temperatures = units.flatMap((unit) => measured(unit.temperature_celsius));
  const powerByGpu = new Map<string, number>();
  for (const unit of units) {
    const latest = latestOf(unit.power_watts);
    const key = `${unit.node}/${String(unit.index)}`;
    if (latest !== null) {
      powerByGpu.set(key, Math.max(powerByGpu.get(key) ?? 0, latest));
    }
  }
  return {
    meanUtilisation:
      utilisation.length === 0
        ? null
        : (sum(utilisation.map(([, value]) => value)) ?? 0) / utilisation.length,
    peakTemperature:
      temperatures.length === 0 ? null : Math.max(...temperatures.map(([, value]) => value)),
    totalPower: sum([...powerByGpu.values()]),
    memoryInUse: latestOf(cluster.gpu_memory_used_bytes),
  };
}

function Figure({ label, value, detail }: { label: string; value: string; detail: string }) {
  return (
    <div className="flex flex-col gap-0.5">
      <dt className="text-sm text-muted">{label}</dt>
      <dd className="text-md font-medium text-ink tabular-nums">{value}</dd>
      <dd className="text-xs text-muted">{detail}</dd>
    </div>
  );
}

function FleetFigures({
  units,
  cluster,
  range,
}: {
  units: readonly UnitSeries[];
  cluster: ClusterSeries;
  range: HistoryRange;
}) {
  const figures = fleetFigures(units, cluster);
  const span = spans[range];
  return (
    <dl className="grid grid-cols-2 gap-x-8 gap-y-5 lg:grid-cols-4">
      <Figure
        label="Average activity"
        value={reading(figures.meanUtilisation, percent)}
        detail={`Average over ${span}`}
      />
      <Figure
        label="Peak temperature"
        value={reading(figures.peakTemperature, celsius)}
        detail={`Hottest reading over ${span}`}
      />
      <Figure
        label="Total power"
        value={reading(figures.totalPower, watts)}
        detail="Latest, one draw per GPU"
      />
      <Figure
        label="GPU memory now"
        value={reading(figures.memoryInUse, gibibytes)}
        detail="Latest, reserved memory included"
      />
    </dl>
  );
}

function Legend({ items }: { items: readonly { name: string; tone: ChartTone }[] }) {
  return (
    <ul className="m-0 flex list-none gap-4 p-0 text-xs text-muted">
      {items.map((item) => (
        <li key={item.name} className="flex items-center gap-1.5">
          <span aria-hidden="true" className={`size-2 rounded-pill ${swatches[item.tone]}`} />
          {item.name}
        </li>
      ))}
    </ul>
  );
}

interface ChartWindow {
  start: number;
  end: number;
  formatTime: (at: number) => string;
}

function Spark({
  name,
  unit,
  series,
  tone,
  format,
  fit,
  window,
}: {
  name: string;
  unit: string;
  series: readonly Sample[];
  tone: ChartTone;
  format: (value: number) => string;
  fit: "zero" | "tight";
  window: ChartWindow;
}) {
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <div className="flex items-baseline justify-between gap-2">
        <span className="text-xs text-muted">{name}</span>
        <span className="font-mono text-sm font-medium tabular-nums text-ink">
          {reading(latestOf(series), format)}
        </span>
      </div>
      <div className={inks[tone]}>
        <AreaChart
        compact
        label={`${name} of ${unit}`}
        layers={[{ name, series, tone, format, fit }]}
        {...window}
      />
      </div>
    </div>
  );
}

function shareOf(used: readonly Sample[], total: readonly Sample[]): Sample[] {
  const installed = new Map(total.map(([at, value]) => [at, value]));
  return used.map(([at, value]) => {
    const whole = installed.get(at) ?? null;
    return [at, value === null || whole === null || whole <= 0 ? null : (value / whole) * 100];
  });
}

function MemoryReading({ cluster, range }: { cluster: ClusterSeries; range: HistoryRange }) {
  const memory = summarise(shareOf(cluster.gpu_memory_used_bytes, cluster.gpu_memory_total_bytes));
  return (
    <p className="max-w-[90ch] text-base text-text">
      {memory === null
        ? `There are no GPU memory readings for ${spans[range]}.`
        : `GPU memory in use was ${percent(memory.latest)} at the latest reading, and between ${percent(memory.min)} and ${percent(memory.max)} over ${spans[range]}.`}
    </p>
  );
}

function ClusterCharts({ cluster, window }: { cluster: ClusterSeries; window: ChartWindow }) {
  return (
    <article
      aria-label="Cluster history"
      className="flex min-w-0 flex-col gap-4"
    >
      <header className="flex flex-wrap items-baseline justify-between gap-2">
        <h3 className="text-base font-medium text-ink">Whole cluster</h3>
        <Legend
          items={[
            { name: "GPU memory in use", tone: "info" },
            { name: "CPU busy", tone: "warn" },
          ]}
        />
      </header>
      <div className="text-info">
        <AreaChart
        label="Share of GPU memory in use and CPU busy across the cluster"
        layers={[
          {
            name: "CPU busy",
            series: cluster.cpu_busy_percent,
            tone: "warn",
            format: percent,
            domain: [0, 100],
          },
          {
            name: "GPU memory in use",
            series: shareOf(cluster.gpu_memory_used_bytes, cluster.gpu_memory_total_bytes),
            tone: "info",
            format: percent,
            domain: [0, 100],
          },
        ]}
        {...window}
      />
      </div>
      <div className="grid grid-cols-2 gap-4">
        <Spark
          name="GPU memory in use"
          unit="the cluster"
          series={cluster.gpu_memory_used_bytes}
          tone="info"
          format={gibibytes}
          fit="zero"
          window={window}
        />
        <Spark
          name="Memory on GPU nodes"
          unit="the cluster"
          series={cluster.gpu_node_memory_used_bytes}
          tone="brand"
          format={gibibytes}
          fit="zero"
          window={window}
        />
      </div>
    </article>
  );
}

function UnitCard({ unit, window }: { unit: UnitSeries; window: ChartWindow }) {
  const title = unitTitle(unit);
  return (
    <article
      aria-label={`${title} history`}
      className="flex min-w-0 flex-col gap-4 rounded-lg bg-bg p-5 shadow-cell"
    >
      <header className="flex flex-wrap items-baseline justify-between gap-2">
        <h3 className="text-base font-medium text-ink">{title}</h3>
        <Legend
          items={[
            { name: "Activity", tone: "brand" },
            { name: "Memory used", tone: "info" },
          ]}
        />
      </header>
      <div className="text-brand">
        <AreaChart
        label={`Activity over memory used on ${title}`}
        layers={[
          {
            name: "Memory used",
            series: unit.memory_used_bytes,
            tone: "info",
            format: gibibytes,
          },
          {
            name: "Activity",
            series: unit.utilisation_percent,
            tone: "brand",
            format: percent,
            domain: [0, 100],
          },
        ]}
        {...window}
      />
      </div>
      <div className="grid grid-cols-2 gap-4">
        <Spark
          name="Temperature"
          unit={title}
          series={unit.temperature_celsius}
          tone="err"
          format={celsius}
          fit="tight"
          window={window}
        />
        <Spark
          name="Power"
          unit={title}
          series={unit.power_watts}
          tone="warn"
          format={watts}
          fit="zero"
          window={window}
        />
      </div>
    </article>
  );
}

function History({ board }: { board: HistoryBoard }) {
  if (board.units.length === 0) {
    return (
      <div className="flex flex-col gap-4">
        <ProblemNotice problem={board.problem} />
        <p className="text-sm text-muted">No GPUs are being watched, so there is no history.</p>
      </div>
    );
  }
  const window: ChartWindow = {
    start: Date.parse(board.start) / 1000,
    end: Date.parse(board.end) / 1000,
    formatTime: axisTime(board.range === "24h" || board.range === "7d"),
  };
  return (
    <div className="flex flex-col gap-4">
      <ProblemNotice problem={board.problem} />
      <MemoryReading cluster={board.cluster} range={board.range} />
      <ClusterCharts cluster={board.cluster} window={window} />
      <details>
        <summary className="cursor-pointer py-1 text-sm font-medium text-ink">Show each GPU, temperature and power</summary>
        <div className="flex flex-col gap-4 pt-4">
          <FleetFigures units={board.units} cluster={board.cluster} range={board.range} />
          <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,420px),1fr))] gap-4">
            {board.units.map((unit) => (
              <UnitCard key={unitTitle(unit)} unit={unit} window={window} />
            ))}
          </div>
        </div>
      </details>
    </div>
  );
}

export function HistorySection() {
  const [range, setRange] = useState<HistoryRange>("1h");
  const history = useQuery(historyQuery(range));
  return (
    <Panel
      title="History"
      actions={
        <Segmented
          label="Time range"
          options={historyRanges.map((value) => ({ value, label: value }))}
          value={range}
          onChange={setRange}
        />
      }
    >
      <QueryStatus
        query={history}
        loading="Reading the history"
        failure="The history could not be read"
      >
        {(board) => <History board={board} />}
      </QueryStatus>
    </Panel>
  );
}

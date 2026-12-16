import { useId } from "react";
import type { ChartTone } from "./AreaChart";
import { dateSteps, emptyRuns, labelEvery, wholeTicks } from "./chartGeometry";

export interface DaySeries {
  name: string;
  tone: ChartTone;
  points: readonly { date: string; value: number }[];
}

interface DayChartProps {
  label: string;
  series: readonly DaySeries[];
  from: string;
  to: string;
  format: (value: number) => string;
  stacked?: boolean;
  every?: "day" | "week";
}

const toneFill: Record<ChartTone, string> = {
  brand: "text-brand",
  info: "text-info",
  ok: "text-ok",
  warn: "text-warn",
  err: "text-err",
};

const barsBelow = 14;
const width = 640;
const height = 220;
const top = 12;
const bottom = 30;
const right = 12;
const charWidth = 7;

export function dayName(date: string): string {
  return new Date(`${date}T00:00:00Z`).toLocaleDateString("en-IN", {
    timeZone: "UTC",
    day: "numeric",
    month: "short",
  });
}

function spanName(
  dates: readonly string[],
  [first, last]: [number, number],
): string {
  const start = dates[first] ?? "";
  const end = dates[last] ?? "";
  return first === last
    ? dayName(start)
    : `${dayName(start)} to ${dayName(end)}`;
}

export function DayChart({
  label,
  series,
  from,
  to,
  format,
  stacked = false,
  every = "day",
}: DayChartProps) {
  const id = useId().replaceAll(":", "");
  const dates = dateSteps(from, to, every === "week" ? 7 : 1);
  const grid = series.map((line) => {
    const known = new Map(
      line.points.map((point) => [point.date, point.value]),
    );
    return dates.map((date) => known.get(date) ?? 0);
  });
  const totals = dates.map((_, index) => {
    const values = grid.map((values) => values[index] ?? 0);
    return stacked
      ? values.reduce((sum, value) => sum + value, 0)
      : Math.max(0, ...values);
  });
  const ticks = wholeTicks(Math.max(0, ...totals));
  const left =
    Math.max(...ticks.values.map((tick) => format(tick).length)) * charWidth +
    14;
  const plotWidth = width - left - right;
  const plotHeight = height - top - bottom;
  const baseline = top + plotHeight;
  const count = Math.max(dates.length, 1);
  const slot = plotWidth / count;
  const centre = (index: number) => left + slot * (index + 0.5);
  const y = (value: number) => baseline - (value / ticks.top) * plotHeight;
  const bars = dates.length < barsBelow;
  const quiet = emptyRuns(totals, bars ? 3 : 2);
  const labelStep = labelEvery(dates.length);
  const reading = (index: number) =>
    `${dayName(dates[index] ?? "")}: ${series.map((line, place) => `${line.name} ${format(grid[place]?.[index] ?? 0)}`).join(", ")}`;
  const summary = series
    .map(
      (line, place) =>
        `${line.name} ${format((grid[place] ?? []).reduce((sum, value) => sum + value, 0))} in all`,
    )
    .join(". ");

  return (
    <figure className="flex flex-col gap-2">
      <svg
        role="img"
        aria-label={`${label}. ${summary}.`}
        viewBox={`0 0 ${String(width)} ${String(height)}`}
        className="block h-auto w-full"
      >
        <defs>
          <pattern
            id={`${id}-quiet`}
            width="6"
            height="6"
            patternUnits="userSpaceOnUse"
            patternTransform="rotate(45)"
          >
            <line
              x1="0"
              y1="0"
              x2="0"
              y2="6"
              strokeWidth="2"
              className="stroke-line"
            />
          </pattern>
        </defs>
        {ticks.values.map((tick) => (
          <g key={tick}>
            <line
              x1={left}
              x2={left + plotWidth}
              y1={y(tick)}
              y2={y(tick)}
              strokeDasharray={tick === 0 ? undefined : "2 4"}
              className="stroke-line"
            />
            <text
              x={left - 8}
              y={y(tick) + 4}
              textAnchor="end"
              className="fill-text font-mono text-xs tabular-nums"
            >
              {format(tick)}
            </text>
          </g>
        ))}
        {dates.map((date, index) =>
          index % labelStep === 0 ? (
            <text
              key={date}
              x={centre(index)}
              y={height - 10}
              textAnchor="middle"
              className="fill-text text-xs"
            >
              {dayName(date)}
            </text>
          ) : null,
        )}
        {quiet.map(([first, last]) => {
          const x = left + slot * first;
          const span = slot * (last - first + 1);
          return (
            <g key={first}>
              <rect
                x={x}
                y={top}
                width={span}
                height={plotHeight}
                fill={`url(#${id}-quiet)`}
                opacity="0.6"
              />
              {span >= 60 ? (
                <text
                  x={x + span / 2}
                  y={top + plotHeight / 2}
                  textAnchor="middle"
                  className="fill-muted text-xs"
                >
                  No use
                </text>
              ) : null}
            </g>
          );
        })}
        {bars ? (
          <Bars
            dates={dates}
            grid={grid}
            series={series}
            stacked={stacked}
            slot={slot}
            left={left}
            y={y}
            reading={reading}
          />
        ) : (
          <Lines
            dates={dates}
            grid={grid}
            series={series}
            stacked={stacked}
            centre={centre}
            baseline={baseline}
            y={y}
          />
        )}
        {bars
          ? null
          : dates.map((date, index) => (
              <rect
                key={date}
                x={left + slot * index}
                y={top}
                width={slot}
                height={plotHeight}
                fill="transparent"
              >
                <title>{reading(index)}</title>
              </rect>
            ))}
      </svg>
      <figcaption className="flex flex-col gap-1 text-sm text-text">
        {series.length > 1 ? (
          <ul
            aria-label={`${label}: legend`}
            className="m-0 flex list-none flex-wrap gap-4 p-0"
          >
            {series.map((line) => (
              <li key={line.name} className="flex items-center gap-1.5">
                <span
                  aria-hidden="true"
                  className={`inline-block size-3 rounded-sm bg-current ${toneFill[line.tone]}`}
                />
                {line.name}
              </li>
            ))}
          </ul>
        ) : null}
        {quiet.length === 0 ? null : (
          <p className="text-muted">{`No use on these days: ${quiet.map((run) => spanName(dates, run)).join(", ")}.`}</p>
        )}
      </figcaption>
    </figure>
  );
}

interface BarsProps {
  dates: readonly string[];
  grid: readonly (readonly number[])[];
  series: readonly DaySeries[];
  stacked: boolean;
  slot: number;
  left: number;
  y: (value: number) => number;
  reading: (index: number) => string;
}

function Bars({
  dates,
  grid,
  series,
  stacked,
  slot,
  left,
  y,
  reading,
}: BarsProps) {
  const body = slot * 0.6;
  const piece = stacked ? body : body / Math.max(series.length, 1);
  return (
    <g>
      {dates.map((date, index) => {
        let below = 0;
        const start = left + slot * index + (slot - body) / 2;
        return (
          <g key={date}>
            <title>{reading(index)}</title>
            {series.map((line, place) => {
              const value = grid[place]?.[index] ?? 0;
              const floor = stacked ? below : 0;
              below += value;
              if (value <= 0) {
                return null;
              }
              return (
                <rect
                  key={line.name}
                  x={stacked ? start : start + piece * place}
                  y={y(floor + value)}
                  width={Math.max(piece - 1, 1)}
                  height={Math.max(y(floor) - y(floor + value), 1)}
                  rx="1.5"
                  fill="currentColor"
                  className={toneFill[line.tone]}
                />
              );
            })}
          </g>
        );
      })}
    </g>
  );
}

interface LinesProps {
  dates: readonly string[];
  grid: readonly (readonly number[])[];
  series: readonly DaySeries[];
  stacked: boolean;
  centre: (index: number) => number;
  baseline: number;
  y: (value: number) => number;
}

function Lines({
  dates,
  grid,
  series,
  stacked,
  centre,
  baseline,
  y,
}: LinesProps) {
  const floors = dates.map(() => 0);
  return (
    <g>
      {series.map((line, place) => {
        const values = grid[place] ?? [];
        const lower = [...floors];
        const upper = values.map((value, index) =>
          stacked ? (lower[index] ?? 0) + value : value,
        );
        if (stacked) {
          upper.forEach((value, index) => {
            floors[index] = value;
          });
        }
        const top = upper.map(
          (value, index) =>
            `${centre(index).toFixed(1)},${y(value).toFixed(1)}`,
        );
        const under = stacked
          ? lower
              .map(
                (value, index) =>
                  `${centre(index).toFixed(1)},${y(value).toFixed(1)}`,
              )
              .reverse()
          : [
              `${centre(dates.length - 1).toFixed(1)},${baseline.toFixed(1)}`,
              `${centre(0).toFixed(1)},${baseline.toFixed(1)}`,
            ];
        return (
          <g key={line.name} className={toneFill[line.tone]}>
            <polygon
              points={[...top, ...under].join(" ")}
              fill="currentColor"
              opacity={stacked ? 0.35 : 0.08}
            />
            <polyline
              points={top.join(" ")}
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinejoin="round"
            />
          </g>
        );
      })}
    </g>
  );
}

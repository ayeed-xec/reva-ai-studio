import { dayName } from "../../ui/DayChart";
import { count } from "./api";

const tones = ["text-brand", "text-info", "text-ok", "text-warn"] as const;
export const mostRateLines = tones.length;

export interface RateLine {
  name: string;
  points: readonly { week: string; percent: number | null }[];
}

interface Spot {
  index: number;
  percent: number;
}

interface PlotLine {
  name: string;
  tone: string;
  values: readonly (number | null)[];
}

interface PlotProps {
  weeks: readonly string[];
  lines: readonly PlotLine[];
  width: number;
  height: number;
  className: string;
}

const steps = [0, 25, 50, 75, 100];
const frame = { left: 44, right: 20, top: 10, bottom: 28 };
const labelRoom = 72;

function spotsOf(values: readonly (number | null)[]): Spot[] {
  return values.flatMap((percent, index) => (percent === null ? [] : [{ index, percent }]));
}

function stretchesOf(values: readonly (number | null)[]): Spot[][] {
  const stretches: Spot[][] = [];
  let before: Spot | undefined;
  for (const spot of spotsOf(values)) {
    if (before !== undefined && spot.index === before.index + 1) {
      stretches.at(-1)?.push(spot);
    } else {
      stretches.push([spot]);
    }
    before = spot;
  }
  return stretches;
}

function described({ name, values }: PlotLine): string {
  const spots = spotsOf(values);
  const last = spots.at(-1);
  if (last === undefined) {
    return `${name}: no data`;
  }
  const percents = spots.map((spot) => spot.percent);
  const missing = values.length - spots.length;
  const note = missing === 0 ? "" : `, no data in ${count(missing)} ${missing === 1 ? "week" : "weeks"}`;
  return `${name}: minimum ${Math.min(...percents).toFixed(0)}%, maximum ${Math.max(...percents).toFixed(0)}%, latest ${last.percent.toFixed(0)}%${note}`;
}

function Plot({ weeks, lines, width, height, className }: PlotProps) {
  const plotWidth = width - frame.left - frame.right;
  const plotHeight = height - frame.top - frame.bottom;
  const x = (index: number) =>
    frame.left + (weeks.length === 1 ? plotWidth / 2 : (index / (weeks.length - 1)) * plotWidth);
  const y = (percent: number) => frame.top + (1 - percent / 100) * plotHeight;
  const every = Math.max(1, Math.ceil((weeks.length * labelRoom) / plotWidth));
  return (
    <svg aria-hidden="true" viewBox={`0 0 ${String(width)} ${String(height)}`} className={`h-auto w-full ${className}`}>
      {steps.map((step) => (
        <g key={step}>
          <line x1={frame.left} x2={width - frame.right} y1={y(step)} y2={y(step)} className="stroke-line" />
          <text x={frame.left - 10} y={y(step) + 4} textAnchor="end" className="fill-muted text-xs tabular-nums">
            {`${String(step)}%`}
          </text>
        </g>
      ))}
      {weeks.map((week, index) =>
        (weeks.length - 1 - index) % every === 0 ? (
          <text key={week} x={x(index)} y={height - 8} textAnchor="middle" className="fill-muted text-xs">
            {dayName(week)}
          </text>
        ) : null,
      )}
      {lines.map((line) => (
        <g key={line.name} className={line.tone}>
          {stretchesOf(line.values).map((stretch) => (
            <polyline
              key={stretch[0]?.index}
              points={stretch.map((spot) => `${x(spot.index).toFixed(1)},${y(spot.percent).toFixed(1)}`).join(" ")}
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinejoin="round"
              strokeLinecap="round"
            />
          ))}
          {spotsOf(line.values).map((spot) => (
            <circle key={spot.index} cx={x(spot.index)} cy={y(spot.percent)} r="4" fill="currentColor">
              <title>{`${line.name}, week of ${dayName(weeks[spot.index] ?? "")}: ${spot.percent.toFixed(0)}%`}</title>
            </circle>
          ))}
        </g>
      ))}
    </svg>
  );
}

interface RateChartProps {
  label: string;
  weeks: readonly string[];
  lines: readonly RateLine[];
  empty: string;
}

export function RateChart({ label, weeks, lines, empty }: RateChartProps) {
  const shown = lines.slice(0, mostRateLines).map((line, index): PlotLine => {
    const known = new Map(line.points.map((point) => [point.week, point.percent]));
    return {
      name: line.name,
      tone: tones[index] ?? "text-brand",
      values: weeks.map((week) => known.get(week) ?? null),
    };
  });
  if (shown.every((line) => spotsOf(line.values).length === 0)) {
    return <p className="text-sm text-muted">{empty}.</p>;
  }
  const gaps = shown.some((line) => line.values.includes(null));
  return (
    <figure className="flex flex-col gap-3">
      <div role="img" aria-label={`${label}. ${shown.map(described).join(". ")}`}>
        <Plot weeks={weeks} lines={shown} width={960} height={270} className="hidden sm:block" />
        <Plot weeks={weeks} lines={shown} width={320} height={210} className="sm:hidden" />
      </div>
      <figcaption className="flex flex-wrap items-center gap-x-5 gap-y-1 text-sm text-text">
        {shown.length < 2
          ? null
          : shown.map((line) => (
              <span key={line.name} className="flex items-center gap-1.5">
                <span aria-hidden="true" className={`size-2.5 rounded-pill bg-current ${line.tone}`} />
                {line.name}
              </span>
            ))}
        {gaps ? <span className="text-muted">Weeks without a point have no data.</span> : null}
      </figcaption>
    </figure>
  );
}

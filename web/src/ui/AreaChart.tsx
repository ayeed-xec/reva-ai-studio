import { useId, useState, type PointerEvent } from "react";
import {
  areaPath,
  nearestValue,
  runsOf,
  smoothPath,
  summarise,
  tightDomain,
  typicalStep,
  zeroBasedDomain,
  type Sample,
} from "./chartGeometry";

export type ChartTone = "brand" | "info" | "ok" | "warn" | "err";

export interface ChartLayer {
  name: string;
  series: readonly Sample[];
  tone: ChartTone;
  format: (value: number) => string;
  domain?: readonly [number, number];
  fit?: "zero" | "tight";
}

interface AreaChartProps {
  label: string;
  layers: readonly ChartLayer[];
  start: number;
  end: number;
  formatTime: (at: number) => string;
  compact?: boolean;
}

interface Frame {
  width: number;
  height: number;
  left: number;
  right: number;
  top: number;
  bottom: number;
}

const roomy: Frame = {
  width: 640,
  height: 210,
  left: 56,
  right: 64,
  top: 10,
  bottom: 26,
};
const small: Frame = {
  width: 240,
  height: 48,
  left: 2,
  right: 2,
  top: 4,
  bottom: 4,
};

const toneClass: Record<ChartTone, string> = {
  brand: "text-brand",
  info: "text-info",
  ok: "text-ok",
  warn: "text-warn",
  err: "text-err",
};

const gridLines = 4;
const labelWidth = 48;
const edgeGap = 0.06;
const noData = "no data";

function domainOf(layer: ChartLayer): readonly [number, number] {
  if (layer.domain !== undefined) {
    return layer.domain;
  }
  return layer.fit === "tight"
    ? tightDomain(layer.series)
    : zeroBasedDomain(layer.series);
}

function describe(layer: ChartLayer): string {
  const summary = summarise(layer.series);
  if (summary === null) {
    return `${layer.name}: ${noData}`;
  }
  const gaps = runsOf(layer.series).length - 1;
  const note =
    gaps > 0
      ? `, ${String(gaps)} ${gaps === 1 ? "gap" : "gaps"} with ${noData}`
      : "";
  return `${layer.name}: minimum ${layer.format(summary.min)}, maximum ${layer.format(summary.max)}, latest ${layer.format(summary.latest)}${note}`;
}

export function AreaChart({
  label,
  layers,
  start,
  end,
  formatTime,
  compact = false,
}: AreaChartProps) {
  const frame = compact ? small : roomy;
  const id = useId().replaceAll(":", "");
  const [hovered, setHovered] = useState<number | null>(null);
  const plotWidth = frame.width - frame.left - frame.right;
  const plotHeight = frame.height - frame.top - frame.bottom;
  const baseline = frame.top + plotHeight;
  const span = Math.max(end - start, 1);
  const x = (at: number) => frame.left + ((at - start) / span) * plotWidth;
  const scaled = layers.map((layer) => {
    const [low, high] = domainOf(layer);
    const range = high - low || 1;
    return {
      layer,
      y: (value: number) =>
        frame.top + (1 - (value - low) / range) * plotHeight,
      low,
      high,
      runs: runsOf(layer.series),
    };
  });
  const front = scaled.at(-1);
  const back = scaled.length > 1 ? scaled[0] : undefined;

  function track(event: PointerEvent<SVGRectElement>) {
    const box = event.currentTarget.getBoundingClientRect();
    if (box.width === 0) {
      return;
    }
    const position = ((event.clientX - box.left) / box.width) * plotWidth;
    setHovered(start + Math.min(Math.max(position / plotWidth, 0), 1) * span);
  }

  const readings =
    hovered === null
      ? []
      : layers.map((layer) => {
          const step = typicalStep(layer.series) ?? span / 50;
          return {
            layer,
            value: nearestValue(layer.series, hovered, step * 1.5),
          };
        });
  const tipLines =
    hovered === null
      ? []
      : [
          formatTime(hovered),
          ...readings.map(
            ({ layer, value }) =>
              `${layer.name} ${value === null ? noData : layer.format(value)}`,
          ),
        ];
  const tipWidth =
    Math.max(...tipLines.map((line) => line.length), 0) * 7.3 + 16;
  const tipHeight = tipLines.length * 15 + 8;
  const tipX =
    hovered === null
      ? 0
      : x(hovered) > frame.left + plotWidth / 2
        ? x(hovered) - tipWidth - 8
        : x(hovered) + 8;

  return (
    <svg
      role="img"
      aria-label={`${label}. ${layers.map(describe).join(". ")}`}
      viewBox={`0 0 ${String(frame.width)} ${String(frame.height)}`}
      className="block h-auto w-full"
    >
      <defs>
        {scaled.map(({ layer }, index) => (
          <linearGradient
            key={layer.name}
            id={`${id}-fill-${String(index)}`}
            x1="0"
            y1="0"
            x2="0"
            y2="1"
          >
            <stop
              offset="0%"
              stopColor="currentColor"
              stopOpacity={index === 0 && back ? 0.22 : 0.4}
            />
            <stop offset="100%" stopColor="currentColor" stopOpacity="0.02" />
          </linearGradient>
        ))}
        <pattern
          id={`${id}-gap`}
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

      {compact
        ? null
        : Array.from({ length: gridLines + 1 }, (_, line) => {
            const fraction = line / gridLines;
            const y = frame.top + (1 - fraction) * plotHeight;
            return (
              <g key={line} className="font-mono text-xs tabular-nums">
                <line
                  x1={frame.left}
                  x2={frame.left + plotWidth}
                  y1={y}
                  y2={y}
                  strokeDasharray={line === 0 ? undefined : "2 4"}
                  className="stroke-line"
                />
                {front === undefined ? null : (
                  <text
                    x={frame.left - 8}
                    y={y + 4}
                    textAnchor="end"
                    className="fill-text"
                  >
                    {front.layer.format(
                      front.low + fraction * (front.high - front.low),
                    )}
                  </text>
                )}
                {back === undefined ? null : (
                  <text
                    x={frame.left + plotWidth + 8}
                    y={y + 4}
                    textAnchor="start"
                    className="fill-text"
                  >
                    {back.layer.format(
                      back.low + fraction * (back.high - back.low),
                    )}
                  </text>
                )}
              </g>
            );
          })}

      {compact ? null : (
        <g className="font-mono text-xs tabular-nums">
          {[0, 0.5, 1].map((fraction) => (
            <text
              key={fraction}
              x={frame.left + fraction * plotWidth}
              y={frame.height - 5}
              textAnchor={
                fraction === 0 ? "start" : fraction === 1 ? "end" : "middle"
              }
              className="fill-text"
            >
              {formatTime(start + fraction * span)}
            </text>
          ))}
        </g>
      )}

      {scaled.map(({ layer, y, runs }, index) => {
        const first = runs[0]?.[0];
        const last = runs.at(-1)?.at(-1);
        const holes: [number, number][] =
          first === undefined || last === undefined
            ? []
            : [
                ...(x(first[0]) - frame.left > edgeGap * plotWidth
                  ? [[start, first[0]] as [number, number]]
                  : []),
                ...runs
                  .slice(1)
                  .map((run, position): [number, number] => [
                    runs[position]?.at(-1)?.[0] ?? start,
                    run[0]?.[0] ?? end,
                  ]),
                ...(frame.left + plotWidth - x(last[0]) > edgeGap * plotWidth
                  ? [[last[0], end] as [number, number]]
                  : []),
              ];
        return (
          <g key={layer.name} className={toneClass[layer.tone]}>
            {holes.map(([from, to]) => (
              <g key={from}>
                <rect
                  x={x(from)}
                  y={frame.top}
                  width={Math.max(x(to) - x(from), 0)}
                  height={plotHeight}
                  fill={`url(#${id}-gap)`}
                  opacity="0.7"
                />
                {compact || x(to) - x(from) < labelWidth ? null : (
                  <text
                    x={(x(from) + x(to)) / 2}
                    y={frame.top + plotHeight / 2 + index * 14}
                    textAnchor="middle"
                    className="fill-muted text-xs"
                  >
                    {noData}
                  </text>
                )}
              </g>
            ))}
            {runs.map((run) => {
              const points = run.map(([at, value]): [number, number] => [
                x(at),
                y(value),
              ]);
              const [only] = points;
              return (
                <g key={run[0]?.[0]}>
                  {points.length > 1 ? (
                    <path
                      d={areaPath(points, baseline)}
                      fill={`url(#${id}-fill-${String(index)})`}
                    />
                  ) : null}
                  {points.length > 1 || only === undefined ? (
                    <path
                      d={smoothPath(points)}
                      fill="none"
                      stroke="currentColor"
                      strokeWidth={index === scaled.length - 1 ? 2 : 1.25}
                      strokeLinejoin="round"
                      strokeLinecap="round"
                    />
                  ) : (
                    <circle
                      cx={only[0]}
                      cy={only[1]}
                      r="2.5"
                      fill="currentColor"
                    />
                  )}
                </g>
              );
            })}
            {runs.length === 0 ? (
              <text
                x={frame.left + plotWidth / 2}
                y={frame.top + plotHeight / 2 + index * 14}
                textAnchor="middle"
                className="fill-muted text-xs"
              >
                {noData}
              </text>
            ) : null}
          </g>
        );
      })}

      {hovered === null ? null : (
        <g>
          <line
            x1={x(hovered)}
            x2={x(hovered)}
            y1={frame.top}
            y2={baseline}
            className="stroke-muted"
            strokeWidth="1"
            strokeDasharray="3 3"
          />
          {readings.map(({ layer, value }, index) => {
            const source = scaled[index];
            return value === null || source === undefined ? null : (
              <circle
                key={layer.name}
                cx={x(hovered)}
                cy={source.y(value)}
                r="3.5"
                strokeWidth="2"
                className={`fill-bg stroke-current ${toneClass[layer.tone]}`}
              />
            );
          })}
          <g
            transform={`translate(${tipX.toFixed(1)},${String(frame.top + 4)})`}
          >
            <rect
              width={tipWidth}
              height={tipHeight}
              rx="6"
              className="fill-bg stroke-line-strong"
            />
            {tipLines.map((line, index) => (
              <text
                key={line}
                x="8"
                y={17 + index * 15}
                className={`font-mono text-xs tabular-nums ${index === 0 ? "fill-muted" : "fill-ink"}`}
              >
                {line}
              </text>
            ))}
          </g>
        </g>
      )}

      <rect
        x={frame.left}
        y={frame.top}
        width={plotWidth}
        height={plotHeight}
        fill="transparent"
        onPointerMove={track}
        onPointerDown={track}
        onPointerLeave={() => {
          setHovered(null);
        }}
      />
    </svg>
  );
}

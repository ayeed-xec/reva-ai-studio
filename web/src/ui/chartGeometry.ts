export type Sample = readonly [number, number | null];
export type Coordinate = readonly [number, number];

export interface Summary {
  min: number;
  max: number;
  latest: number;
}

export function measured(series: readonly Sample[]): [number, number][] {
  return series.flatMap(([at, value]): [number, number][] => (value === null ? [] : [[at, value]]));
}

export function runsOf(series: readonly Sample[]): [number, number][][] {
  const runs: [number, number][][] = [];
  let current: [number, number][] = [];
  for (const [at, value] of series) {
    if (value === null) {
      if (current.length > 0) {
        runs.push(current);
        current = [];
      }
    } else {
      current.push([at, value]);
    }
  }
  if (current.length > 0) {
    runs.push(current);
  }
  return runs;
}

export function summarise(series: readonly Sample[]): Summary | null {
  const values = measured(series);
  const last = values.at(-1);
  if (last === undefined) {
    return null;
  }
  const numbers = values.map(([, value]) => value);
  return { min: Math.min(...numbers), max: Math.max(...numbers), latest: last[1] };
}

export function zeroBasedDomain(series: readonly Sample[]): [number, number] {
  const summary = summarise(series);
  return [0, summary === null || summary.max <= 0 ? 1 : summary.max * 1.1];
}

export function tightDomain(series: readonly Sample[]): [number, number] {
  const summary = summarise(series);
  if (summary === null) {
    return [0, 1];
  }
  const margin = Math.max((summary.max - summary.min) * 0.15, 1);
  return [summary.min - margin, summary.max + margin];
}

export function smoothPath(points: readonly Coordinate[]): string {
  const [first, ...rest] = points;
  if (first === undefined) {
    return '';
  }
  if (rest.length === 0) {
    return `M${fixed(first[0])},${fixed(first[1])}`;
  }
  const tangents = tangentsOf(points);
  let path = `M${fixed(first[0])},${fixed(first[1])}`;
  points.slice(1).forEach(([x, y], index) => {
    const [x0, y0] = points[index] ?? first;
    const reach = (x - x0) / 3;
    const out = tangents[index] ?? 0;
    const into = tangents[index + 1] ?? 0;
    path += `C${fixed(x0 + reach)},${fixed(y0 + out * reach)},${fixed(x - reach)},${fixed(y - into * reach)},${fixed(x)},${fixed(y)}`;
  });
  return path;
}

export function areaPath(points: readonly Coordinate[], baseline: number): string {
  const first = points[0];
  const last = points.at(-1);
  if (first === undefined || last === undefined) {
    return '';
  }
  return `${smoothPath(points)}L${fixed(last[0])},${fixed(baseline)}L${fixed(first[0])},${fixed(baseline)}Z`;
}

export function typicalStep(series: readonly Sample[]): number | null {
  let step: number | null = null;
  series.forEach(([at], index) => {
    const before = series[index - 1]?.[0];
    if (before !== undefined && at > before && (step === null || at - before < step)) {
      step = at - before;
    }
  });
  return step;
}

export function nearestValue(
  series: readonly Sample[],
  at: number,
  tolerance: number,
): number | null {
  let best: Sample | null = null;
  for (const sample of series) {
    if (best === null || Math.abs(sample[0] - at) < Math.abs(best[0] - at)) {
      best = sample;
    }
  }
  if (best === null || Math.abs(best[0] - at) > tolerance) {
    return null;
  }
  return best[1];
}

function tangentsOf(points: readonly Coordinate[]): number[] {
  const widths: number[] = [];
  const slopes: number[] = [];
  points.slice(1).forEach(([x, y], index) => {
    const [x0, y0] = points[index] ?? [x, y];
    const width = x - x0;
    widths.push(width);
    slopes.push(width === 0 ? 0 : (y - y0) / width);
  });
  const tangents = [slopes[0] ?? 0];
  for (let index = 1; index < slopes.length; index += 1) {
    const before = slopes[index - 1] ?? 0;
    const after = slopes[index] ?? 0;
    const widthBefore = widths[index - 1] ?? 1;
    const widthAfter = widths[index] ?? 1;
    const weighted = (before * widthAfter + after * widthBefore) / (widthBefore + widthAfter);
    tangents.push(
      (Math.sign(before) + Math.sign(after)) *
        Math.min(Math.abs(before), Math.abs(after), 0.5 * Math.abs(weighted)),
    );
  }
  tangents.push(slopes.at(-1) ?? 0);
  return tangents;
}

function fixed(value: number): string {
  return value.toFixed(1);
}

export interface Ticks {
  top: number;
  step: number;
  values: number[];
}

export function wholeTicks(max: number, count = 4): Ticks {
  if (!(max > 0)) {
    return { top: 1, step: 1, values: [0, 1] };
  }
  const rough = max / count;
  const magnitude = 10 ** Math.floor(Math.log10(rough));
  const step = Math.max(1, [1, 2, 5, 10].map((factor) => factor * magnitude).find((candidate) => candidate >= rough) ?? 10 * magnitude);
  const top = Math.ceil(max / step) * step;
  return { top, step, values: Array.from({ length: Math.round(top / step) + 1 }, (_, index) => index * step) };
}

const dayMs = 24 * 60 * 60 * 1000;

export function dateSteps(from: string, to: string, everyDays = 1): string[] {
  const start = Date.parse(`${from}T00:00:00Z`);
  const end = Date.parse(`${to}T00:00:00Z`);
  if (Number.isNaN(start) || Number.isNaN(end) || end < start) {
    return [];
  }
  const dates: string[] = [];
  for (let at = start; at <= end; at += everyDays * dayMs) {
    dates.push(new Date(at).toISOString().slice(0, 10));
  }
  return dates;
}

export function monthSteps(from: string, to: string): string[] {
  const start = new Date(`${from}T00:00:00Z`);
  const end = Date.parse(`${to}T00:00:00Z`);
  if (Number.isNaN(start.getTime()) || Number.isNaN(end) || end < start.getTime()) {
    return [];
  }
  const dates: string[] = [];
  for (let month = start.getUTCMonth(); ; month += 1) {
    const at = Date.UTC(start.getUTCFullYear(), month, 1);
    if (at > end) {
      return dates;
    }
    dates.push(new Date(at).toISOString().slice(0, 10));
  }
}

export function emptyRuns(totals: readonly number[], shortest = 2): [number, number][] {
  const runs: [number, number][] = [];
  let begin = -1;
  for (const [index, total] of totals.entries()) {
    if (total === 0) {
      if (begin < 0) {
        begin = index;
      }
    } else if (begin >= 0) {
      runs.push([begin, index - 1]);
      begin = -1;
    }
  }
  if (begin >= 0) {
    runs.push([begin, totals.length - 1]);
  }
  return runs.filter(([first, last]) => last - first + 1 >= shortest);
}

export function labelEvery(count: number, most = 7): number {
  return Math.max(1, Math.ceil(count / most));
}

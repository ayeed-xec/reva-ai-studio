import type { ExtraProps } from 'react-markdown';

type HastElement = NonNullable<ExtraProps['node']>;
type HastChild = HastElement['children'][number];

export const calloutKinds = {
  definition: 'Definition',
  theorem: 'Theorem',
  example: 'Example',
  warning: 'Warning',
  'key-idea': 'Key idea',
} as const;

export type CalloutKind = keyof typeof calloutKinds;

export const plainLanguages = ['mermaid', 'chart', 'prediction', ...Object.keys(calloutKinds)];

export interface ChartSeries {
  name: string;
  points: readonly (readonly [number, number])[];
}

export interface ChartSpec {
  title: string;
  x: string;
  series: readonly ChartSeries[];
}

export interface PredictionSpec {
  question: string;
  options: readonly string[];
  answer: number;
  explanation: string;
}

const MAX_SERIES = 4;
const MAX_POINTS = 500;

export function isCallout(language: string): language is CalloutKind {
  return Object.hasOwn(calloutKinds, language);
}

export function safeUrl(url: string): string {
  const trimmed = url.trim();
  if (trimmed.startsWith('#') || /^(https?:|mailto:)/i.test(trimmed)) {
    return trimmed;
  }
  return '';
}

export function hasMath(text: string): boolean {
  return /\$(?!\s)[^$\n]*[^\s$]\$(?!\d)|\$\$|\\\(|\\\[/.test(text);
}

export function textOf(node: HastChild | HastElement): string {
  if (node.type === 'text') {
    return node.value;
  }
  if (node.type === 'element') {
    return node.children.map(textOf).join('');
  }
  return '';
}

export function languageOf(node: HastElement): string {
  const classes = node.properties.className;
  const list = Array.isArray(classes) ? classes : [];
  const found = list.find((name) => typeof name === 'string' && name.startsWith('language-'));
  return typeof found === 'string' ? found.slice('language-'.length) : '';
}

function rowsOf(node: HastChild | HastElement): HastElement[] {
  if (node.type !== 'element') {
    return [];
  }
  if (node.tagName === 'tr') {
    return [node];
  }
  return node.children.flatMap(rowsOf);
}

function csvCell(value: string): string {
  return /[",\n]/.test(value) ? `"${value.replaceAll('"', '""')}"` : value;
}

export function tableCsv(table: HastElement): string {
  return rowsOf(table)
    .map((row) =>
      row.children
        .filter((cell) => cell.type === 'element')
        .map((cell) => csvCell(textOf(cell).trim()))
        .join(','),
    )
    .join('\n');
}

export function seriesCsv(spec: ChartSpec): string {
  const lines = ['series,x,y'];
  for (const series of spec.series) {
    for (const [x, y] of series.points) {
      lines.push([csvCell(series.name), String(x), String(y)].join(','));
    }
  }
  return lines.join('\n');
}

function record(value: unknown): Record<string, unknown> | undefined {
  return typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : undefined;
}

function parsed(source: string): Record<string, unknown> | undefined {
  try {
    return record(JSON.parse(source));
  } catch {
    return undefined;
  }
}

function point(value: unknown): readonly [number, number] | undefined {
  if (!Array.isArray(value) || value.length !== 2) {
    return undefined;
  }
  const [x, y] = value as unknown[];
  return typeof x === 'number' && typeof y === 'number' && Number.isFinite(x) && Number.isFinite(y) ? [x, y] : undefined;
}

export function parseChart(source: string): ChartSpec | undefined {
  const spec = parsed(source);
  if (spec === undefined || !Array.isArray(spec.series) || spec.series.length === 0 || spec.series.length > MAX_SERIES) {
    return undefined;
  }
  const series: ChartSeries[] = [];
  for (const entry of spec.series as unknown[]) {
    const fields = record(entry);
    if (fields === undefined || typeof fields.name !== 'string' || !Array.isArray(fields.points)) {
      return undefined;
    }
    const points = (fields.points as unknown[]).map(point);
    if (points.length < 2 || points.length > MAX_POINTS || points.some((entry) => entry === undefined)) {
      return undefined;
    }
    const sorted = (points as (readonly [number, number])[]).toSorted((left, right) => left[0] - right[0]);
    series.push({ name: fields.name, points: sorted });
  }
  return {
    title: typeof spec.title === 'string' ? spec.title : 'Chart',
    x: typeof spec.x === 'string' ? spec.x : 'x',
    series,
  };
}

export function parsePrediction(source: string): PredictionSpec | undefined {
  const spec = parsed(source);
  if (spec === undefined || typeof spec.question !== 'string' || !Array.isArray(spec.options)) {
    return undefined;
  }
  const options = spec.options as unknown[];
  if (options.length < 2 || options.length > 6 || options.some((option) => typeof option !== 'string')) {
    return undefined;
  }
  const answer = spec.answer;
  if (typeof answer !== 'number' || !Number.isInteger(answer) || answer < 0 || answer >= options.length) {
    return undefined;
  }
  return {
    question: spec.question,
    options: options as string[],
    answer,
    explanation: typeof spec.explanation === 'string' ? spec.explanation : '',
  };
}

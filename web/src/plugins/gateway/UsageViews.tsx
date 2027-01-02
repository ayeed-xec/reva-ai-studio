import type { ReactNode } from 'react';
import { DayChart } from '../../ui/DayChart';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { Meter } from '../../ui/Meter';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { studioDayAfter } from '../../ui/formatDate';
import { EmptyState } from '../../ui/states';
import {
  measureLabels,
  periodLabels,
  resetsAt,
  shortTokens,
  tokens,
  type BudgetStatus,
  type Bucket,
  type UsagePoint,
  type UsageSlice,
  type UsageTotals,
} from './usageApi';

interface UsageOverviewProps {
  numbers: ReactNode;
  chart: ReactNode;
  empty: boolean;
}

export function UsageOverview({ numbers, chart, empty }: UsageOverviewProps) {
  return (
    <div className={`grid gap-4 ${empty ? '' : 'lg:grid-cols-[15rem_minmax(0,1fr)]'}`}>
      {numbers}
      {chart}
    </div>
  );
}

export function Totals({ totals }: { totals: UsageTotals }) {
  return (
    <KpiRow>
      <Kpi label="Input tokens" value={tokens(totals.input_tokens)} />
      <Kpi label="Output tokens" value={tokens(totals.output_tokens)} />
      <Kpi
        label="Requests"
        value={tokens(totals.requests)}
        {...(totals.refused > 0 ? { detail: `${tokens(totals.refused)} refused` } : {})}
      />
    </KpiRow>
  );
}

export function inAndOut(use: { input_tokens: number; output_tokens: number }): string {
  return `${tokens(use.input_tokens)} in, ${tokens(use.output_tokens)} out`;
}

const weekDays = 7;

function firstWeek(known: string, from: string): string {
  let week = known;
  while (studioDayAfter(week, 1 - weekDays) > from) {
    week = studioDayAfter(week, -weekDays);
  }
  return week;
}

interface TokensPanelProps {
  title: string;
  label: string;
  series: readonly UsagePoint[];
  from: string;
  to: string;
  bucket?: Bucket;
  actions?: ReactNode;
}

export function TokensPanel({ title, label, series, from, to, bucket = 'day', actions }: TokensPanelProps) {
  const points = series.map((point) => ({ ...point, date: point.start.slice(0, 10) }));
  const [first] = points;
  if (first === undefined) {
    return <EmptyState title="No tokens used in this range" detail="Usage appears here once someone asks a model." />;
  }
  const weekly = bucket === 'week';
  return (
    <Panel title={title} actions={actions}>
      <DayChart
        label={label}
        from={weekly ? firstWeek(first.date, from) : from}
        to={to}
        every={bucket}
        format={shortTokens}
        stacked
        series={[
          {
            name: 'Input tokens',
            tone: 'info',
            points: points.map((point) => ({ date: point.date, value: point.input_tokens })),
          },
          {
            name: 'Output tokens',
            tone: 'brand',
            points: points.map((point) => ({ date: point.date, value: point.output_tokens })),
          },
        ]}
      />
    </Panel>
  );
}

export function QuietLine({ children }: { children: string }) {
  return (
    <p className="rounded-lg bg-side px-6 py-5 text-sm text-muted in-data-panel:rounded-none in-data-panel:bg-transparent in-data-panel:pt-1">
      {children}
    </p>
  );
}

interface TwoLinesProps {
  main: ReactNode;
  more: ReactNode;
}

export function TwoLines({ main, more }: TwoLinesProps) {
  return (
    <span className="flex min-w-0 flex-col gap-0.5">
      <span className="text-ink">{main}</span>
      <span className="font-sans text-xs text-muted">{more}</span>
    </span>
  );
}

export function RowAction({ children }: { children: ReactNode }) {
  return <span className="flex justify-end font-sans">{children}</span>;
}

interface SliceTableProps {
  caption: string;
  heading: string;
  rows: readonly UsageSlice[];
  name?: (slice: UsageSlice) => ReactNode;
}

export function SliceTable({ caption, heading, rows, name }: SliceTableProps) {
  if (rows.length === 0) {
    return <QuietLine>Nothing in this range.</QuietLine>;
  }
  return (
    <Table
      caption={caption}
      rows={rows}
      rowKey={(slice) => slice.key}
      columns={[
        { header: heading, cell: (slice) => (name === undefined ? slice.label : name(slice)) },
        { header: 'Requests', numeric: true, cell: (slice) => tokens(slice.requests) },
        {
          header: 'Tokens',
          numeric: true,
          cell: (slice) => <TwoLines main={tokens(slice.input_tokens + slice.output_tokens)} more={inAndOut(slice)} />,
        },
      ]}
    />
  );
}

type Whose = 'mine' | 'theirs';

const setFor: Record<Whose, Record<BudgetStatus['set_for'], string>> = {
  mine: { role: 'for your role', batch: 'for your batch', person: 'for you' },
  theirs: { role: 'for their role', batch: 'for their batch', person: 'for this person' },
};

function BudgetLine({ budget, whose }: { budget: BudgetStatus; whose: Whose }) {
  const period = periodLabels[budget.period];
  if (budget.limit_tokens === null) {
    return (
      <li className="flex flex-col gap-2">
        <span className="text-base font-medium text-ink">{period} budget: no limit</span>
        <span className="text-sm text-muted">
          {tokens(budget.used_tokens)} {measureLabels[budget.measure].toLowerCase()} used so far, set {setFor[whose][budget.set_for]}.
        </span>
      </li>
    );
  }
  const limit = budget.limit_tokens + budget.top_up_tokens;
  const percent = budget.percent_used ?? 0;
  const tone = percent >= 100 ? 'err' : percent >= budget.warn_percent ? 'warn' : 'ok';
  return (
    <li className="flex flex-col gap-2">
      <span className="flex flex-wrap items-center gap-2 text-base font-medium text-ink">
        {period} budget
        <Pill tone={tone}>{`${String(Math.min(percent, 100))}% used`}</Pill>
        {budget.lifted ? <Pill tone="info">Cap lifted</Pill> : null}
      </span>
      <Meter label={`${period} budget used`} value={Math.min(budget.used_tokens, limit)} max={Math.max(limit, 1)} />
      <span className="text-sm text-muted">
        {tokens(budget.used_tokens)} of {tokens(limit)} {measureLabels[budget.measure].toLowerCase()}
        {budget.top_up_tokens > 0 ? `, including a top-up of ${tokens(budget.top_up_tokens)}` : ''}.{' '}
        {tokens(budget.remaining_tokens ?? 0)} left. Resets {resetsAt(budget.resets_at)} IST. Set {setFor[whose][budget.set_for]}.
      </span>
    </li>
  );
}

interface BudgetListProps {
  budgets: readonly BudgetStatus[];
  enforced: boolean;
  whose?: Whose;
}

export function BudgetList({ budgets, enforced, whose = 'mine' }: BudgetListProps) {
  if (budgets.length === 0) {
    return (
      <p className="text-sm text-muted">
        {whose === 'mine'
          ? 'No token budget applies to you. Use the models as your coursework needs.'
          : 'No token budget applies to this person.'}
      </p>
    );
  }
  return (
    <div className="flex flex-col gap-5">
      {enforced ? null : (
        <p className="text-sm text-muted">
          Budgets are being measured but not enforced yet, so nobody is stopped when they reach one.
        </p>
      )}
      <ul className="m-0 flex list-none flex-col gap-6 p-0">
        {budgets.map((budget) => (
          <BudgetLine key={budget.period} budget={budget} whose={whose} />
        ))}
      </ul>
    </div>
  );
}

import type { ReactNode } from 'react';
import { AreaChart } from '../../ui/AreaChart';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { Meter } from '../../ui/Meter';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import {
  measureLabels,
  periodLabels,
  resetsAt,
  shortTokens,
  tokens,
  type BudgetStatus,
  type UsagePoint,
  type UsageSlice,
  type UsageTotals,
} from './usageApi';

const day = 24 * 60 * 60 * 1000;

function instant(date: string): number {
  return new Date(`${date}T00:00:00+05:30`).getTime();
}

function dateLabel(at: number): string {
  return new Date(at).toLocaleDateString('en-IN', { timeZone: 'Asia/Kolkata', day: 'numeric', month: 'short' });
}

export function TotalsRow({ totals, label }: { totals: UsageTotals; label: string }) {
  return (
    <KpiRow>
      <Kpi label={`${label}: input tokens`} value={tokens(totals.input_tokens)} />
      <Kpi label={`${label}: output tokens`} value={tokens(totals.output_tokens)} />
      <Kpi
        label={`${label}: requests`}
        value={tokens(totals.requests)}
        {...(totals.refused > 0 ? { detail: `${tokens(totals.refused)} refused` } : {})}
      />
    </KpiRow>
  );
}

interface TokensChartProps {
  label: string;
  series: readonly UsagePoint[];
  from: string;
  to: string;
}

export function TokensChart({ label, series, from, to }: TokensChartProps) {
  if (series.length === 0) {
    return <EmptyState title="No tokens used in this range" detail="Usage appears here once someone asks a model." />;
  }
  return (
    <AreaChart
      label={label}
      start={instant(from)}
      end={instant(to) + day - 1}
      formatTime={dateLabel}
      layers={[
        {
          name: 'Input tokens',
          tone: 'info',
          format: shortTokens,
          series: series.map((point) => [instant(point.start), point.input_tokens] as const),
        },
        {
          name: 'Output tokens',
          tone: 'brand',
          format: shortTokens,
          series: series.map((point) => [instant(point.start), point.output_tokens] as const),
        },
      ]}
    />
  );
}

interface SliceTableProps {
  caption: string;
  heading: string;
  rows: readonly UsageSlice[];
  name?: (slice: UsageSlice) => ReactNode;
}

export function SliceTable({ caption, heading, rows, name }: SliceTableProps) {
  if (rows.length === 0) {
    return <p className="text-sm text-muted">Nothing in this range.</p>;
  }
  return (
    <Table
      caption={caption}
      rows={rows}
      rowKey={(slice) => slice.key}
      columns={[
        { header: heading, cell: (slice) => (name === undefined ? slice.label : name(slice)) },
        { header: 'Requests', numeric: true, cell: (slice) => tokens(slice.requests) },
        { header: 'Input tokens', numeric: true, cell: (slice) => tokens(slice.input_tokens) },
        { header: 'Output tokens', numeric: true, cell: (slice) => tokens(slice.output_tokens) },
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
      <li className="flex flex-col gap-1">
        <span className="text-sm font-semibold text-ink">{period} budget: no limit</span>
        <span className="text-xs text-muted">
          {tokens(budget.used_tokens)} {measureLabels[budget.measure].toLowerCase()} used so far, set {setFor[whose][budget.set_for]}.
        </span>
      </li>
    );
  }
  const limit = budget.limit_tokens + budget.top_up_tokens;
  const percent = budget.percent_used ?? 0;
  const tone = percent >= 100 ? 'err' : percent >= budget.warn_percent ? 'warn' : 'ok';
  return (
    <li className="flex flex-col gap-1">
      <span className="flex flex-wrap items-center gap-2 text-sm font-semibold text-ink">
        {period} budget
        <Pill tone={tone}>{`${String(Math.min(percent, 100))}% used`}</Pill>
        {budget.lifted ? <Pill tone="info">Cap lifted</Pill> : null}
      </span>
      <Meter label={`${period} budget used`} value={Math.min(budget.used_tokens, limit)} max={Math.max(limit, 1)} />
      <span className="text-xs text-muted">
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
    <div className="flex flex-col gap-3">
      {enforced ? null : (
        <p className="text-sm text-muted">
          Budgets are being measured but not enforced yet, so nobody is stopped when they reach one.
        </p>
      )}
      <ul className="m-0 flex list-none flex-col gap-4 p-0">
        {budgets.map((budget) => (
          <BudgetLine key={budget.period} budget={budget} whose={whose} />
        ))}
      </ul>
    </div>
  );
}

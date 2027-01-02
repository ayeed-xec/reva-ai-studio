import type { ReactNode } from 'react';
import { Meter } from './Meter';

export function KpiRow({ children }: { children: ReactNode }) {
  return (
    <dl className="grid grid-cols-[repeat(auto-fit,minmax(170px,1fr))] gap-3">
      {children}
    </dl>
  );
}

interface KpiProps {
  label: string;
  value: string;
  detail?: string;
  progress?: { value: number; max: number } | undefined;
}

export function Kpi({ label, value, detail, progress }: KpiProps) {
  return (
    <div className="rounded-lg bg-bg px-6 py-5 shadow-cell">
      <dt className="text-sm text-muted">{label}</dt>
      <dd className="mt-1 text-xl font-medium tracking-tight text-ink tabular-nums">{value}</dd>
      {progress === undefined ? null : (
        <dd className="mt-2">
          <Meter label={label} value={progress.value} max={progress.max} />
        </dd>
      )}
      {detail === undefined ? null : <dd className="mt-2 text-xs text-muted">{detail}</dd>}
    </div>
  );
}

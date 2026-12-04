import type { ReactNode } from 'react';
import { Meter } from './Meter';

export function KpiRow({ children }: { children: ReactNode }) {
  return (
    <dl className="grid grid-cols-[repeat(auto-fit,minmax(170px,1fr))] overflow-hidden rounded-box border border-line bg-bg shadow-card">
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
    <div className="border-r border-line px-3.5 py-3 last:border-r-0">
      <dt className="text-xs text-muted">{label}</dt>
      <dd className="mt-0.5 text-lg font-semibold text-ink">{value}</dd>
      {progress === undefined ? null : (
        <dd className="mt-2">
          <Meter label={label} value={progress.value} max={progress.max} />
        </dd>
      )}
      {detail === undefined ? null : <dd className="mt-2 text-xs text-muted">{detail}</dd>}
    </div>
  );
}

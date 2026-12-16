import type { ReactNode } from "react";
import { Meter } from "./Meter";

export function KpiRow({ children }: { children: ReactNode }) {
  return (
    <dl className="grid grid-cols-[repeat(auto-fit,minmax(170px,1fr))] overflow-hidden rounded-lg border border-line bg-bg shadow-card">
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
    <div className="-mb-px border-r border-b border-line px-4 py-3.5 last:border-r-0">
      <dt className="text-xs font-medium text-muted">{label}</dt>
      <dd className="mt-1 text-xl font-semibold tracking-tight text-ink tabular-nums">
        {value}
      </dd>
      {progress === undefined ? null : (
        <dd className="mt-2">
          <Meter label={label} value={progress.value} max={progress.max} />
        </dd>
      )}
      {detail === undefined ? null : (
        <dd className="mt-2 text-xs text-muted">{detail}</dd>
      )}
    </div>
  );
}

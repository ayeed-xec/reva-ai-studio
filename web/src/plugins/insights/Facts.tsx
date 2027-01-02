import type { ReactNode } from "react";

export function Facts({ label, children }: { label: string; children: ReactNode }) {
  return (
    <dl aria-label={label} className="grid gap-x-10 gap-y-5 rounded-lg bg-side px-6 py-5 sm:grid-cols-[repeat(auto-fit,minmax(150px,1fr))]">
      {children}
    </dl>
  );
}

export function Fact({ label, value, detail }: { label: string; value: string; detail?: string }) {
  return (
    <div className="flex flex-col gap-0.5">
      <dt className="text-sm text-muted">{label}</dt>
      <dd className="text-md font-medium text-ink tabular-nums">{value}</dd>
      {detail === undefined ? null : <dd className="text-xs text-muted">{detail}</dd>}
    </div>
  );
}

export function Stacked({ main, under }: { main: ReactNode; under: string }) {
  return (
    <span className="flex flex-col gap-0.5">
      <span>{main}</span>
      {under === "" ? null : <span className="font-sans text-xs text-muted">{under}</span>}
    </span>
  );
}

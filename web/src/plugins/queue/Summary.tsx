import type { ReactNode } from 'react';

export interface SummaryFact {
  label: string;
  value: string;
}

interface SummaryProps {
  title: string;
  facts: readonly SummaryFact[];
  children: ReactNode;
}

export function Summary({ title, facts, children }: SummaryProps) {
  return (
    <>
      <h2 className="text-md font-medium tracking-tight text-ink">{title}</h2>
      <dl className="flex flex-col gap-3 text-sm">
        {facts.map(({ label, value }) => (
          <div key={label} className="flex items-baseline justify-between gap-4">
            <dt className="shrink-0 text-muted">{label}</dt>
            <dd className="min-w-0 text-right font-medium break-words text-ink">{value}</dd>
          </div>
        ))}
      </dl>
      {children}
    </>
  );
}

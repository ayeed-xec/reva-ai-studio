import type { ReactNode } from 'react';

export function Rows({ label, children }: { label: string; children: ReactNode }) {
  return (
    <ul
      aria-label={label}
      className="rounded-lg bg-bg shadow-cell in-data-panel:rounded-none in-data-panel:shadow-none lg:grid lg:grid-cols-[minmax(0,1fr)_max-content_minmax(0,max-content)_max-content] lg:gap-x-8"
    >
      {children}
    </ul>
  );
}

interface RowProps {
  label?: string;
  title: ReactNode;
  code?: string;
  note?: ReactNode;
  status?: ReactNode;
  facts?: ReactNode;
  actions?: ReactNode;
  children?: ReactNode;
}

export function Row({ label, title, code, note, status, facts, actions, children }: RowProps) {
  return (
    <li
      aria-label={label}
      className="flex flex-col gap-3 border-t border-line/70 px-6 py-4 first:border-t-0 lg:col-span-full lg:grid lg:grid-cols-subgrid lg:items-center lg:gap-x-8 lg:gap-y-3">
      <div className="flex min-w-0 flex-col gap-0.5">
        <div className="text-base font-medium break-words text-ink">{title}</div>
        {code === undefined ? null : <div className="font-mono text-xs break-all text-muted">{code}</div>}
        {note === undefined || note === null ? null : (
          <div className="max-w-[64ch] text-sm break-words text-muted">{note}</div>
        )}
      </div>
      <div className="flex flex-wrap items-center gap-1 empty:hidden lg:empty:block">{status}</div>
      <div className="max-w-[18rem] text-sm text-muted tabular-nums empty:hidden lg:empty:block">{facts}</div>
      <div className="flex flex-wrap items-center gap-2 empty:hidden lg:flex-nowrap lg:justify-end lg:empty:block">{actions}</div>
      {children === undefined || children === null ? null : <div className="lg:col-span-full">{children}</div>}
    </li>
  );
}

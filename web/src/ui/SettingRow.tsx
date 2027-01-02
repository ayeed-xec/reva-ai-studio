import type { ReactNode } from 'react';

interface SettingRowProps {
  title: string;
  detail?: ReactNode;
  children: ReactNode;
}

export function SettingRow({ title, detail, children }: SettingRowProps) {
  return (
    <div className="grid items-center gap-x-10 gap-y-3 py-5 md:grid-cols-[minmax(0,1fr)_minmax(0,20rem)]">
      <div className="flex min-w-0 flex-col gap-1">
        <h3 className="text-base font-medium text-ink">{title}</h3>
        {detail === undefined ? null : <div className="max-w-[60ch] text-sm text-muted">{detail}</div>}
      </div>
      <div className="flex min-w-0 flex-col gap-2 md:items-end">{children}</div>
    </div>
  );
}

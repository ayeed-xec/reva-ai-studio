import { useId, type ReactNode } from 'react';

interface PanelProps {
  title: string;
  actions?: ReactNode;
  flush?: boolean;
  id?: string;
  children: ReactNode;
}

export function Panel({ title, actions, flush = false, id, children }: PanelProps) {
  const titleId = useId();
  return (
    <section id={id} aria-labelledby={titleId} className="rounded-box border border-line bg-bg shadow-card">
      <header className="flex items-center justify-between gap-2 border-b border-line px-3.5 py-3">
        <h2 id={titleId} className="text-base font-semibold text-ink">
          {title}
        </h2>
        {actions}
      </header>
      <div className={flush ? undefined : 'p-4'}>{children}</div>
    </section>
  );
}

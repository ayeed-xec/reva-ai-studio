import { useId, type ReactNode } from 'react';

interface PanelProps {
  title: string;
  description?: ReactNode;
  actions?: ReactNode;
  flush?: boolean;
  id?: string;
  children: ReactNode;
}

export function Panel({ title, description, actions, flush = false, id, children }: PanelProps) {
  const titleId = useId();
  return (
    <section
      id={id}
      aria-labelledby={titleId}
      data-panel
      className="overflow-hidden rounded-lg bg-bg shadow-cell"
    >
      <header className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2 px-6 pt-5 pb-3">
        <div className="min-w-0">
          <h2 id={titleId} className="text-md font-medium tracking-tight text-ink">
            {title}
          </h2>
          {description === undefined ? null : <p className="mt-0.5 text-sm text-muted">{description}</p>}
        </div>
        {actions === undefined ? null : <div className="flex flex-wrap items-center gap-2">{actions}</div>}
      </header>
      <div className={flush ? 'pb-2' : 'px-6 pb-6'}>{children}</div>
    </section>
  );
}

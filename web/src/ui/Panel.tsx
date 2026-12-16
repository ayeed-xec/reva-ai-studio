import { useId, type ReactNode } from "react";

interface PanelProps {
  title: string;
  description?: ReactNode;
  actions?: ReactNode;
  flush?: boolean;
  id?: string;
  children: ReactNode;
}

export function Panel({
  title,
  description,
  actions,
  flush = false,
  id,
  children,
}: PanelProps) {
  const titleId = useId();
  return (
    <section
      id={id}
      aria-labelledby={titleId}
      className="overflow-hidden rounded-lg border border-line bg-bg shadow-card"
    >
      <header className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2 border-b border-line px-4 py-3">
        <div className="min-w-0">
          <h2 id={titleId} className="text-base font-semibold text-ink">
            {title}
          </h2>
          {description === undefined ? null : (
            <p className="mt-0.5 text-xs text-muted">{description}</p>
          )}
        </div>
        {actions === undefined ? null : (
          <div className="flex flex-wrap items-center gap-2">{actions}</div>
        )}
      </header>
      <div className={flush ? undefined : "p-4"}>{children}</div>
    </section>
  );
}

import { useId, type ReactNode } from 'react';

interface PartProps {
  title: string;
  actions?: ReactNode;
  children: ReactNode;
}

export function Part({ title, actions, children }: PartProps) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex flex-col gap-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 id={id} className="min-w-0 text-lg font-medium tracking-tight break-words text-ink">
          {title}
        </h2>
        {actions}
      </div>
      {children}
    </section>
  );
}

import type { ReactNode } from 'react';
import { StudioApiError } from '../../api/client';

interface RequestSectionProps {
  id: string;
  title: string;
  waiting: number | undefined;
  lead: ReactNode;
  children: ReactNode;
}

export function waitingText(waiting: number) {
  return waiting === 1 ? '1 waiting' : `${String(waiting)} waiting`;
}

export function RequestSection({ id, title, waiting, lead, children }: RequestSectionProps) {
  return (
    <section aria-labelledby={id} className="grid gap-3">
      <div>
        <div className="flex flex-wrap items-baseline gap-2">
          <h2 id={id} className="text-base font-semibold text-ink">
            {title}
          </h2>
          {waiting === undefined ? null : <span className="text-sm text-muted">{waitingText(waiting)}</span>}
        </div>
        <p className="text-sm text-muted">{lead}</p>
      </div>
      {children}
    </section>
  );
}

export function NothingWaiting({ what }: { what: string }) {
  return <p className="text-sm text-muted">{`No ${what} are waiting.`}</p>;
}

export function notServedHere(error: unknown) {
  return error instanceof StudioApiError && error.status === 404;
}

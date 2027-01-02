import type { UseQueryResult } from '@tanstack/react-query';
import type { ReactNode } from 'react';
import { StudioApiError } from '../../api/client';
import { QueryStatus } from '../../shell/QueryStatus';

interface RequestSectionProps<T> {
  id: string;
  title: string;
  query: UseQueryResult<T[]>;
  waiting: number | undefined;
  lead: string;
  children: (list: T[]) => ReactNode;
}

export function waitingText(waiting: number) {
  return waiting === 1 ? '1 waiting' : `${String(waiting)} waiting`;
}

export function notServedHere(error: unknown) {
  return error instanceof StudioApiError && error.status === 404;
}

export function RequestSection<T>({ id, title, query, waiting, lead, children }: RequestSectionProps<T>) {
  if (query.isPending || notServedHere(query.error) || query.data?.length === 0) {
    return null;
  }
  return (
    <section aria-labelledby={id} className="flex flex-col gap-4">
      <div className="flex flex-col gap-1">
        <div className="flex flex-wrap items-baseline gap-x-3">
          <h2 id={id} className="text-lg font-medium tracking-tight text-ink">
            {title}
          </h2>
          {waiting === undefined || waiting === 0 ? null : (
            <span className="text-sm text-muted">{waitingText(waiting)}</span>
          )}
        </div>
        <p className="max-w-[75ch] text-sm text-muted">{lead}</p>
      </div>
      <QueryStatus query={query} loading="Loading the requests" failure="The requests could not be loaded">
        {children}
      </QueryStatus>
    </section>
  );
}

export function RequestList({ label, children }: { label: string; children: ReactNode }) {
  return (
    <ul aria-label={label} className="flex flex-col gap-4">
      {children}
    </ul>
  );
}

interface RequestCardProps {
  person: string;
  about: string;
  status?: ReactNode;
  ask: string;
  reason?: string;
  actions?: ReactNode;
  children?: ReactNode;
}

export function RequestCard({ person, about, status, ask, reason, actions, children }: RequestCardProps) {
  return (
    <li className="flex flex-col gap-5 rounded-lg bg-bg p-6 shadow-cell">
      <div className="flex flex-wrap items-start justify-between gap-x-10 gap-y-4">
        <div className="flex min-w-0 flex-1 basis-72 flex-col gap-2">
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
            <h3 className="text-md font-medium tracking-tight text-ink">{person}</h3>
            {status}
          </div>
          <p className="text-sm break-words text-muted">{about}</p>
          <p className="text-base font-medium text-ink">{ask}</p>
          {reason === undefined ? null : <p className="max-w-[75ch] text-base break-words text-text">{reason}</p>}
        </div>
        {actions === undefined ? null : <div className="flex flex-wrap items-center gap-2">{actions}</div>}
      </div>
      {children}
    </li>
  );
}

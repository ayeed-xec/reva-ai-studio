import type { UseQueryResult } from '@tanstack/react-query';
import { useId, type ReactNode } from 'react';
import { Link } from 'react-router';
import { StudioApiError } from '../../api/client';
import { Button, ButtonLink } from '../../ui/Button';
import { Pill, type PillTone } from '../../ui/Pill';
import { Skeleton } from '../../ui/states';

export interface TaskItem {
  key: string;
  label: string;
  meta: string;
  to: string;
  tone?: PillTone;
  flag?: string;
}

export interface TaskSummary {
  tone: PillTone;
  status: string;
  headline: string;
  items?: readonly TaskItem[];
  action: { label: string; to: string };
}

interface TaskCardProps<T> {
  title: string;
  query: UseQueryResult<T>;
  summarize: (data: T) => TaskSummary | null;
}

interface FrameProps {
  title: string;
  status?: string;
  tone?: PillTone;
  children: ReactNode;
}

function Frame({ title, status, tone, children }: FrameProps) {
  const titleId = useId();
  return (
    <section aria-labelledby={titleId} className="flex flex-col gap-3 rounded-box border border-line bg-bg p-4 shadow-card">
      <header className="flex items-start justify-between gap-2">
        <h3 id={titleId} className="text-base font-semibold text-ink">
          {title}
        </h3>
        {status === undefined ? null : <Pill tone={tone}>{status}</Pill>}
      </header>
      {children}
    </section>
  );
}

export function TaskCard<T>({ title, query, summarize }: TaskCardProps<T>) {
  if (query.isPending) {
    return (
      <Frame title={title}>
        <div role="status" className="flex flex-col gap-2">
          <span className="sr-only">{`Loading ${title.toLowerCase()}`}</span>
          <Skeleton className="h-6 w-3/4" />
          <Skeleton className="h-4 w-1/2" />
          <Skeleton className="mt-2 h-8 w-32" />
        </div>
      </Frame>
    );
  }
  if (query.data === undefined) {
    if (query.error instanceof StudioApiError && (query.error.status === 403 || query.error.status === 404)) {
      return null;
    }
    return (
      <Frame title={title} status="Could not load" tone="err">
        <p className="text-sm text-muted">
          {query.error instanceof StudioApiError ? query.error.message : 'Check your network connection, then try again.'}
        </p>
        <div>
          <Button
            onClick={() => {
              void query.refetch();
            }}
          >
            Try again
          </Button>
        </div>
      </Frame>
    );
  }
  const summary = summarize(query.data);
  if (summary === null) {
    return null;
  }
  return (
    <Frame title={title} status={summary.status} tone={summary.tone}>
      <p className="text-md font-medium text-ink">{summary.headline}</p>
      {summary.items === undefined || summary.items.length === 0 ? null : (
        <ul className="-mx-2 flex flex-col">
          {summary.items.map((item) => (
            <li key={item.key}>
              <Link
                to={item.to}
                className="flex items-center justify-between gap-3 rounded-box px-2 py-1.5 no-underline hover:bg-hover focus-visible:outline-2 focus-visible:outline-action"
              >
                <span className="flex min-w-0 flex-col">
                  <span className="truncate text-sm font-medium text-ink">{item.label}</span>
                  <span className="text-xs text-muted">{item.meta}</span>
                </span>
                {item.flag === undefined ? null : <Pill tone={item.tone}>{item.flag}</Pill>}
              </Link>
            </li>
          ))}
        </ul>
      )}
      <div className="mt-auto pt-1">
        <ButtonLink to={summary.action.to}>{summary.action.label}</ButtonLink>
      </div>
    </Frame>
  );
}

import type { UseQueryResult } from '@tanstack/react-query';
import { createContext, useContext, useId, type ReactNode } from 'react';
import { Link } from 'react-router';
import { StudioApiError } from '../../api/client';
import { Button, ButtonLink } from '../../ui/Button';
import { LabCover } from '../../ui/LabCover';
import { Pill, type PillTone } from '../../ui/Pill';
import { Skeleton } from '../../ui/states';

export interface TaskItem {
  key: string;
  label: string;
  meta: string;
  to: string;
  tone?: PillTone;
  flag?: string;
  lab?: string;
}

export interface TaskSummary {
  tone: PillTone;
  status: string;
  headline: string;
  items?: readonly TaskItem[];
  action: { label: string; to: string };
}

export const TaskLayout = createContext<'cards' | 'rows'>('cards');

interface TaskCardProps<T> {
  title: string;
  query: UseQueryResult<T>;
  summarize: (data: T) => TaskSummary | null;
}

interface FrameProps {
  title: string;
  status?: string;
  tone?: PillTone;
  action?: ReactNode;
  children: ReactNode;
}

function Frame({ title, status, tone, action, children }: FrameProps) {
  const titleId = useId();
  const layout = useContext(TaskLayout);
  if (layout === 'rows') {
    return (
      <section
        aria-labelledby={titleId}
        className="grid items-start gap-x-8 gap-y-3 px-6 py-5 md:grid-cols-[13rem_minmax(0,1fr)_11.5rem]"
      >
        <header className="flex flex-wrap items-center justify-between gap-2 md:min-h-10 md:flex-col md:flex-nowrap md:items-start">
          <h3 id={titleId} className="text-base font-medium tracking-tight text-ink">
            {title}
          </h3>
          {status === undefined ? null : <Pill tone={tone}>{status}</Pill>}
        </header>
        <div className="flex min-w-0 flex-col gap-2">{children}</div>
        <div className="grid max-md:justify-items-start">{action}</div>
      </section>
    );
  }
  return (
    <section aria-labelledby={titleId} className="flex flex-col gap-4 rounded-panel bg-bg p-6 shadow-cell sm:p-7">
      <header className="flex items-start justify-between gap-2">
        <h3 id={titleId} className="text-md font-medium tracking-tight text-ink">
          {title}
        </h3>
        {status === undefined ? null : <Pill tone={tone}>{status}</Pill>}
      </header>
      {children}
      {action === undefined ? null : <div className="mt-auto pt-1">{action}</div>}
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
      <Frame
        title={title}
        status="Could not load"
        tone="err"
        action={
          <Button
            onClick={() => {
              void query.refetch();
            }}
          >
            Try again
          </Button>
        }
      >
        <p className="line-clamp-3 text-sm break-words text-muted">
          {query.error instanceof StudioApiError ? query.error.message : 'Check your network connection, then try again.'}
        </p>
      </Frame>
    );
  }
  const summary = summarize(query.data);
  if (summary === null) {
    return null;
  }
  return (
    <Frame
      title={title}
      status={summary.status}
      tone={summary.tone}
      action={<ButtonLink to={summary.action.to}>{summary.action.label}</ButtonLink>}
    >
      <p className="text-base text-muted">{summary.headline}</p>
      {summary.items === undefined || summary.items.length === 0 ? null : (
        <ul className="-mx-3 flex flex-col gap-1">
          {summary.items.map((item) => (
            <li key={item.key}>
              <Link
                to={item.to}
                className="flex items-center justify-between gap-4 rounded-box px-3 py-2.5 no-underline hover:bg-side focus-visible:outline-2 focus-visible:outline-action"
              >
                {item.lab === undefined ? null : (
                  <span className="h-11 w-16 shrink-0 overflow-hidden rounded-sm">
                    <LabCover lab={item.lab} title={item.label} />
                  </span>
                )}
                <span className="mr-auto flex min-w-0 flex-col">
                  <span className="truncate text-base font-medium text-ink">{item.label}</span>
                  <span className="truncate text-sm text-muted">{item.meta}</span>
                </span>
                {item.flag === undefined ? null : <Pill tone={item.tone}>{item.flag}</Pill>}
              </Link>
            </li>
          ))}
        </ul>
      )}
    </Frame>
  );
}

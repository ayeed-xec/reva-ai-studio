import type { ReactNode } from 'react';
import { Link } from 'react-router';
import { CoverThumb } from './CoverThumb';

interface LabRowProps {
  cover: string | null;
  title: string;
  to: string;
  topic?: string | undefined;
  facts: readonly ReactNode[];
  children?: ReactNode;
}

export function LabRow({ cover, title, to, topic, facts, children }: LabRowProps) {
  return (
    <li className="grid grid-cols-[6rem_minmax(0,1fr)] items-center gap-x-5 gap-y-3 py-3 sm:grid-cols-[7rem_minmax(0,1fr)_auto]">
      <div className="aspect-[16/10] self-start overflow-hidden rounded-box sm:self-center">
        <CoverThumb cover={cover} title={title} />
      </div>
      <div className="flex min-w-0 flex-col gap-0.5">
        <Link to={to} className="text-base font-medium text-ink no-underline hover:text-action">
          {title}
        </Link>
        {topic === undefined ? null : <p className="text-sm text-text">{topic}</p>}
        <p className="flex flex-wrap gap-x-4 gap-y-0.5 text-sm text-muted">
          {facts.map((fact, index) => (
            <span key={String(index)}>{fact}</span>
          ))}
        </p>
      </div>
      {children === undefined ? null : <div className="col-start-2 sm:col-start-auto">{children}</div>}
    </li>
  );
}

export function LabRows({ label, children }: { label: string; children: ReactNode }) {
  return (
    <ul aria-label={label} className="flex flex-col">
      {children}
    </ul>
  );
}

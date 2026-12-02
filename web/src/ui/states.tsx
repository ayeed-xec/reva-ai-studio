import type { ReactNode } from 'react';
import { Button } from './Button';

interface StateFrameProps {
  title: string;
  detail: string;
  role?: 'alert';
  children?: ReactNode;
}

function StateFrame({ title, detail, role, children }: StateFrameProps) {
  return (
    <div
      role={role}
      className="flex flex-col items-center gap-2 rounded-box border border-dashed border-line-strong bg-side px-6 py-10 text-center"
    >
      <h2 className="text-md font-semibold text-ink">{title}</h2>
      <p className="max-w-prose text-sm text-muted">{detail}</p>
      {children === undefined ? null : <div className="mt-2 flex flex-wrap justify-center gap-2">{children}</div>}
    </div>
  );
}

export function LoadingState({ label }: { label: string }) {
  return (
    <div role="status" className="flex items-center gap-2 px-1 py-6 text-sm text-muted">
      <span aria-hidden="true" className="size-4 animate-spin rounded-pill border-2 border-line border-t-action" />
      {label}
    </div>
  );
}

interface EmptyStateProps {
  title: string;
  detail: string;
  action?: ReactNode;
}

export function EmptyState({ title, detail, action }: EmptyStateProps) {
  return (
    <StateFrame title={title} detail={detail}>
      {action}
    </StateFrame>
  );
}

interface ErrorStateProps {
  title: string;
  detail: string;
  retryLabel?: string;
  onRetry?: () => void;
}

export function ErrorState({ title, detail, retryLabel = 'Try again', onRetry }: ErrorStateProps) {
  return (
    <StateFrame title={title} detail={detail} role="alert">
      {onRetry === undefined ? undefined : (
        <Button variant="primary" onClick={onRetry}>
          {retryLabel}
        </Button>
      )}
    </StateFrame>
  );
}

interface DeniedStateProps {
  detail: string;
}

export function DeniedState({ detail }: DeniedStateProps) {
  return <StateFrame title="You do not have access to this page" detail={detail} />;
}

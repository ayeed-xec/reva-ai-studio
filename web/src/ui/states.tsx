import { createContext, useContext, type ReactNode } from 'react';
import { Button } from './Button';
import { DotArt } from './DotArt';

export const HelpContactContext = createContext<string | null>(null);

function HelpContact() {
  const contact = useContext(HelpContactContext);
  if (contact === null) {
    return null;
  }
  return <p className="max-w-prose text-xs text-muted">To reach the AI Lab administrators: {contact}</p>;
}

interface StateFrameProps {
  title: string;
  detail: string;
  role?: 'alert';
  help?: boolean;
  children?: ReactNode;
}

function StateFrame({ title, detail, role, help = false, children }: StateFrameProps) {
  return (
    <div
      role={role}
      className="flex flex-col items-center gap-2 rounded-panel bg-bg px-6 pt-10 pb-12 text-center shadow-cell motion-safe:animate-fade-in"
    >
      <div aria-hidden="true" className="mb-4 h-20 w-44 overflow-hidden rounded-lg bg-ink">
        <DotArt across={22} down={10} seed={title.length} />
      </div>
      <h2 className="text-lg font-medium tracking-tight text-ink">{title}</h2>
      <p className="max-w-[52ch] text-base text-muted">{detail}</p>
      {children === undefined || children === null ? null : (
        <div className="mt-4 flex flex-wrap justify-center gap-2">{children}</div>
      )}
      {help ? <HelpContact /> : null}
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

export function Skeleton({ className }: { className: string }) {
  return <span aria-hidden="true" className={`block animate-pulse rounded-box bg-hover ${className}`} />;
}

export function PageSkeleton({ label }: { label: string }) {
  return (
    <div role="status" className="flex flex-col gap-5">
      <span className="sr-only">{label}</span>
      <div aria-hidden="true" className="flex flex-col gap-2">
        <Skeleton className="h-7 w-64 max-w-full" />
        <Skeleton className="h-4 w-96 max-w-full" />
      </div>
      <div aria-hidden="true" className="grid grid-cols-[repeat(auto-fit,minmax(260px,1fr))] gap-4">
        <Skeleton className="h-36" />
        <Skeleton className="h-36" />
        <Skeleton className="h-36" />
      </div>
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
    <StateFrame title={title} detail={detail} help>
      {action}
    </StateFrame>
  );
}

interface ErrorStateProps {
  title: string;
  detail: string;
  details?: string;
  retryLabel?: string;
  onRetry?: () => void;
}

export function ErrorState({ title, detail, details, retryLabel = 'Try again', onRetry }: ErrorStateProps) {
  return (
    <StateFrame title={title} detail={detail} role="alert">
      {details === undefined ? null : (
        <details className="max-w-prose text-left text-xs text-muted">
          <summary className="cursor-pointer">Details</summary>
          <p className="mt-1 font-mono break-words">{details}</p>
        </details>
      )}
      {onRetry === undefined ? undefined : (
        <Button onClick={onRetry}>
          {retryLabel}
        </Button>
      )}
    </StateFrame>
  );
}

interface DeniedStateProps {
  title?: string;
  detail: string;
  action?: ReactNode;
}

export function DeniedState({ title = 'You do not have access to this page', detail, action }: DeniedStateProps) {
  return (
    <StateFrame title={title} detail={detail} help>
      {action}
    </StateFrame>
  );
}

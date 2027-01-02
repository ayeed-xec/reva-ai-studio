import { Button, buttonClass } from '../ui/Button';

interface ConnectionNoticeProps {
  ended: boolean;
  onRetry: () => void;
}

export function ConnectionNotice({ ended, onRetry }: ConnectionNoticeProps) {
  return (
    <div role="alert" className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3 bg-warn-bg px-5 py-3 text-sm text-warn sm:px-8">
      <p>
        {ended
          ? 'You have been signed out. This page is still open, but nothing new is saved until you sign in again.'
          : 'The studio cannot be reached. This page is still open. Keep it open until the connection is back.'}
      </p>
      <div className="flex gap-2">
        {ended ? (
          <a href="/" target="_blank" rel="noreferrer" className={buttonClass('secondary', 'sm')}>
            Sign in in a new tab
          </a>
        ) : null}
        <Button size="sm" variant="ghost" onClick={onRetry}>
          {ended ? 'I have signed in' : 'Try again'}
        </Button>
      </div>
    </div>
  );
}

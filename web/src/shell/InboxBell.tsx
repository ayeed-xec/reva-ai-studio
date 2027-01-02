import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { Icon } from '../ui/Icon';
import { inboxPath, inboxQuery } from './inbox';

const refreshMs = 2 * 60 * 1000;

export function InboxBell() {
  const unread = useQuery({ ...inboxQuery, staleTime: refreshMs / 2, refetchInterval: refreshMs, retry: false }).data?.unread ?? 0;
  const label = unread === 0 ? 'My messages' : `My messages, ${String(unread)} unread`;
  return (
    <Link
      to={inboxPath}
      aria-label={label}
      title={label}
      className="relative flex size-9 items-center justify-center rounded-pill text-ink no-underline hover:bg-hover focus-visible:outline-2 focus-visible:outline-action"
    >
      <Icon name="bell" />
      {unread === 0 ? null : (
        <span
          aria-hidden="true"
          className="absolute -top-0.5 -right-0.5 flex h-4.5 min-w-4.5 items-center justify-center rounded-pill bg-button px-1 text-xs font-medium text-bg ring-2 ring-bg"
        >
          {unread > 9 ? '9+' : unread}
        </span>
      )}
    </Link>
  );
}

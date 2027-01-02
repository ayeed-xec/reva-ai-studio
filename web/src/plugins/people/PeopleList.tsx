import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Link } from 'react-router';
import { StudioApiError } from '../../api/client';
import { initials } from '../../shell/persona';
import { useRights } from '../../shell/useRights';
import { Icon } from '../../ui/Icon';
import { Pill } from '../../ui/Pill';
import { Segmented } from '../../ui/Segmented';
import { EmptyState } from '../../ui/states';
import { clusterAccountsQuery, keyHoldersQuery, type UserSummary } from './api';
import { contactOf, lastSignIn } from './person';
import { SearchBox } from './SearchBox';

const BATCHES_SHOWN = 2;

function batchesOf(user: UserSummary) {
  const more = user.cohorts.length - BATCHES_SHOWN;
  return more > 0
    ? `${user.cohorts.slice(0, BATCHES_SHOWN).join(', ')} and ${String(more)} more`
    : user.cohorts.join(', ');
}

function PersonRow({ user, access }: { user: UserSummary; access: string }) {
  return (
    <li className="group relative grid grid-cols-[2.75rem_minmax(0,1fr)_1rem] items-center gap-x-4 gap-y-1 rounded-lg p-3 hover:bg-side md:grid-cols-[2.75rem_minmax(0,1.4fr)_minmax(0,1fr)_11rem_1rem]">
      <span
        aria-hidden="true"
        className="flex size-11 items-center justify-center rounded-pill bg-side text-sm font-medium text-ink group-hover:bg-bg"
      >
        {initials(user.display_name)}
      </span>
      <div className="flex min-w-0 flex-col">
        <span className="flex flex-wrap items-center gap-2">
          <Link
            to={`/admin/users?person=${user.id}`}
            className="text-base font-medium text-ink no-underline after:absolute after:inset-0 after:rounded-lg"
          >
            {user.display_name}
          </Link>
          {user.disabled_at === null ? null : <Pill tone="err">Disabled</Pill>}
        </span>
        <span className="truncate text-sm text-muted">{contactOf(user)}</span>
      </div>
      <div className="flex min-w-0 flex-col max-md:col-start-2 max-md:row-start-2">
        <span className="text-sm text-ink">
          {user.roles.length === 0 ? 'No role yet' : user.roles.map((role) => role.name).join(', ')}
        </span>
        <span className="truncate text-sm text-muted">{batchesOf(user)}</span>
      </div>
      <div className="flex min-w-0 flex-col max-md:col-start-2 max-md:row-start-3">
        <span className="text-sm text-text">{user.signed_in_at === null ? lastSignIn(user) : `Signed in ${lastSignIn(user)}`}</span>
        <span className="text-sm text-muted">{access}</span>
      </div>
      <span className="text-muted group-hover:text-ink max-md:col-start-3 max-md:row-start-1">
        <Icon name="forward" size={16} />
      </span>
    </li>
  );
}

function useAccess() {
  const rights = useRights();
  const seesCluster = rights.everywhere('clusterops.read');
  const holders = useQuery({ ...keyHoldersQuery, enabled: rights.everywhere('gateway.configure') });
  const accounts = useQuery({ ...clusterAccountsQuery, enabled: seesCluster });
  const served = !(accounts.error instanceof StudioApiError && accounts.error.status === 404);
  return {
    unreachable: seesCluster && accounts.isError && served,
    of: (user: UserSummary) => {
      const held = [
        holders.data?.includes(user.id) === true ? 'access key' : null,
        accounts.data?.some((entry) => entry.user === user.id && entry.on) === true ? 'cluster access' : null,
      ].filter((part) => part !== null);
      return held.length === 0 ? '' : `Has ${held.join(', ')}`;
    },
  };
}

export function PeopleList({ users }: { users: readonly UserSummary[] }) {
  const [search, setSearch] = useState('');
  const [role, setRole] = useState('all');
  const access = useAccess();
  const roles = [...new Map(users.flatMap((user) => user.roles.map((held) => [held.id, held.name] as const)))]
    .sort(([, left], [, right]) => left.localeCompare(right))
    .map(([id, name]) => ({
      value: id,
      label: `${name} (${String(users.filter((user) => user.roles.some((held) => held.id === id)).length)})`,
    }));
  const chosen = roles.some((option) => option.value === role) ? role : 'all';
  const wanted = search.trim().toLowerCase();
  const shown = users.filter(
    (user) =>
      (chosen === 'all' || user.roles.some((held) => held.id === chosen)) &&
      [user.display_name, user.email ?? '', user.username ?? '', ...user.cohorts].join(' ').toLowerCase().includes(wanted),
  );
  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div className="max-w-full overflow-x-auto whitespace-nowrap">
          <div className="w-max">
            <Segmented
              label="People by role"
              options={[{ value: 'all', label: `All (${String(users.length)})` }, ...roles]}
              value={chosen}
              onChange={setRole}
            />
          </div>
        </div>
        <SearchBox label="Search people" value={search} onChange={setSearch} />
      </div>
      {access.unreachable ? (
        <p className="text-sm text-muted">Cluster not reachable, so cluster access is not shown.</p>
      ) : null}
      {shown.length === 0 ? (
        <EmptyState title="Nobody matches" detail="Try part of a name, email address or batch, or choose another role." />
      ) : (
        <ul aria-label="People" className="-mx-3 flex flex-col gap-1">
          {shown.map((user) => (
            <PersonRow key={user.id} user={user} access={access.of(user)} />
          ))}
        </ul>
      )}
    </div>
  );
}

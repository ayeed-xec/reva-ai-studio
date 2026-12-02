import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { Tabs } from '../../ui/Tabs';
import { EmptyState } from '../../ui/states';
import { usersQuery, type UserSummary } from './api';

function UserTable({ caption, users }: { caption: string; users: readonly UserSummary[] }) {
  if (users.length === 0) {
    return <EmptyState title="Nobody with this role has signed in" detail="People appear here after their first sign-in." />;
  }
  return (
    <Table
      caption={caption}
      rows={users}
      rowKey={(user) => user.id}
      columns={[
        { header: 'Name', cell: (user) => user.display_name },
        {
          header: 'Roles',
          cell: (user) =>
            user.roles.length === 0 ? (
              '—'
            ) : (
              <span className="flex flex-wrap gap-1">
                {user.roles.map((role) => (
                  <Pill key={role.id}>{role.name}</Pill>
                ))}
              </span>
            ),
        },
        { header: 'Batches', cell: (user) => (user.cohorts.length === 0 ? '—' : user.cohorts.join(', ')) },
        {
          header: 'Signs in with',
          cell: (user) =>
            user.username === null ? 'REVA account' : <span className="font-mono">{user.username}</span>,
        },
        { header: 'Email', cell: (user) => user.email ?? '—' },
        { header: 'Added', cell: (user) => new Date(user.created_at).toLocaleDateString() },
      ]}
    />
  );
}

function UsersByRole({ users }: { users: readonly UserSummary[] }) {
  const roles = new Map(users.flatMap((user) => user.roles.map((role) => [role.id, role.name] as const)));
  const byName = [...roles].sort(([, left], [, right]) => left.localeCompare(right));
  return (
    <Tabs
      label="Users by role"
      tabs={[
        {
          id: 'all',
          label: `All (${String(users.length)})`,
          panel: <UserTable caption="Studio users" users={users} />,
        },
        ...byName.map(([id, name]) => {
          const holders = users.filter((user) => user.roles.some((role) => role.id === id));
          return {
            id,
            label: `${name} (${String(holders.length)})`,
            panel: <UserTable caption={`Studio users: ${name}`} users={holders} />,
          };
        }),
      ]}
    />
  );
}

export default function UsersPage() {
  const users = useQuery(usersQuery);
  return (
    <>
      <PageHead
        title="Users and roles"
        subtitle="Everyone who has signed in to REVA AI Studio, their roles and the batches they belong to."
      />
      <QueryStatus query={users} loading="Loading the users" failure="The user list could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="Nobody has signed in yet"
              detail="People appear here the first time they sign in with their REVA account."
            />
          ) : (
            <UsersByRole users={list} />
          )
        }
      </QueryStatus>
    </>
  );
}

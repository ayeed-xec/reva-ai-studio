import { useQuery } from '@tanstack/react-query';
import type { Persona } from '../../api/client';
import { personaLabels } from '../../shell/persona';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { Tabs } from '../../ui/Tabs';
import { EmptyState } from '../../ui/states';
import { usersQuery, type UserSummary } from './api';
import { RolesPanel } from './RolesPanel';

const personaTabs: readonly { persona: Persona; label: string }[] = [
  { persona: 'student', label: 'Students' },
  { persona: 'faculty', label: 'Faculty' },
  { persona: 'researcher', label: 'Researchers' },
  { persona: 'admin', label: 'Admins' },
];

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
        { header: 'Persona', cell: (user) => <Pill>{personaLabels[user.persona]}</Pill> },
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

function UsersByPersona({ users }: { users: readonly UserSummary[] }) {
  return (
    <Tabs
      label="Users by persona"
      tabs={[
        {
          id: 'all',
          label: `All (${String(users.length)})`,
          panel: <UserTable caption="Studio users" users={users} />,
        },
        ...personaTabs.map(({ persona, label }) => {
          const holders = users.filter((user) => user.persona === persona);
          return {
            id: persona,
            label: `${label} (${String(holders.length)})`,
            panel: <UserTable caption={`Studio users: ${label}`} users={holders} />,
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
        subtitle="Everyone who has signed in to REVA AI Studio, their persona and the batches they belong to."
      />
      <QueryStatus query={users} loading="Loading the users" failure="The user list could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="Nobody has signed in yet"
              detail="People appear here the first time they sign in with their REVA account."
            />
          ) : (
            <UsersByPersona users={list} />
          )
        }
      </QueryStatus>
      <RolesPanel />
    </>
  );
}

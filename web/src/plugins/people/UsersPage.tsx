import { queryOptions, useQuery } from '@tanstack/react-query';
import { answerOf, studioApi } from '../../api/client';
import { personaLabels } from '../../shell/persona';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';

const usersQuery = queryOptions({
  queryKey: ['people', 'users'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/users'))).users,
});

export default function UsersPage() {
  const users = useQuery(usersQuery);
  return (
    <>
      <PageHead title="Users" subtitle="Everyone who has signed in to REVA AI Studio, and their persona." />
      <QueryStatus query={users} loading="Loading the users" failure="The user list could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="Nobody has signed in yet"
              detail="People appear here the first time they sign in with their REVA account."
            />
          ) : (
            <Table
              caption="Studio users"
              rows={list}
              rowKey={(user) => user.id}
              columns={[
                { header: 'Name', cell: (user) => user.display_name },
                { header: 'Persona', cell: (user) => <Pill>{personaLabels[user.persona]}</Pill> },
                {
                  header: 'Signs in with',
                  cell: (user) =>
                    user.username === null ? 'REVA account' : <span className="font-mono">{user.username}</span>,
                },
                { header: 'Email', cell: (user) => user.email ?? '—' },
                { header: 'Added', cell: (user) => new Date(user.created_at).toLocaleDateString() },
              ]}
            />
          )
        }
      </QueryStatus>
    </>
  );
}

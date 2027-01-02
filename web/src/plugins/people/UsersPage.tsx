import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { useSearchParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { currentUserQuery, useRights } from '../../shell/useRights';
import { Button, ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { AddPersonForm } from './AddPersonForm';
import { studioRolesQuery, usersQuery, type UserSummary } from './api';
import { PeopleList } from './PeopleList';
import { personaRoles } from './personas';
import { PersonView } from './PersonView';

function RoleHelp() {
  const roles = useQuery(studioRolesQuery);
  const described = personaRoles(roles.data ?? []);
  if (described.length === 0) {
    return null;
  }
  return (
    <details className="rounded-lg bg-bg px-6 py-4 shadow-cell">
      <summary className="cursor-pointer text-sm font-medium text-ink">What each role means</summary>
      <dl className="grid gap-x-8 gap-y-4 pt-4 pb-2 text-sm sm:grid-cols-2 xl:grid-cols-3">
        {described.map((role) => (
          <div key={role.id}>
            <dt className="font-medium text-ink">{role.name}</dt>
            <dd className="break-words text-muted">{role.description}</dd>
          </div>
        ))}
      </dl>
    </details>
  );
}

function ChosenPerson({ id, everyone }: { id: string; everyone: readonly UserSummary[] }) {
  const me = useQuery(currentUserQuery).data;
  const user = everyone.find((candidate) => candidate.id === id);
  if (user === undefined) {
    return (
      <EmptyState
        title="This person is not on the list"
        detail="Their record may have been removed."
        action={<ButtonLink to="/admin/users">All people</ButtonLink>}
      />
    );
  }
  const admins = everyone.filter(
    (person) => person.disabled_at === null && person.roles.some((role) => role.key === 'admin'),
  ).length;
  return <PersonView key={user.id} user={user} lock={{ self: me?.id, admins }} />;
}

function Everyone() {
  const users = useQuery(usersQuery);
  const managesRoles = useRights().everywhere('roles.manage');
  const [adding, setAdding] = useState(false);
  return (
    <>
      <PageHead
        title="People"
        subtitle="Open a person to change their role or access, or to disable someone who has left."
        actions={
          managesRoles && !adding ? (
            <Button
              variant="primary"
              onClick={() => {
                setAdding(true);
              }}
            >
              Add a person
            </Button>
          ) : null
        }
      />
      {adding ? (
        <AddPersonForm
          onDone={() => {
            setAdding(false);
          }}
        />
      ) : null}
      <QueryStatus query={users} loading="Loading the people" failure="The list of people could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="Nobody is on the list yet"
              detail="People appear here the first time they sign in with their REVA account. To set someone's role before then, choose Add a person."
            />
          ) : (
            <PeopleList users={list} />
          )
        }
      </QueryStatus>
      {managesRoles ? <RoleHelp /> : null}
    </>
  );
}

export default function UsersPage() {
  const users = useQuery(usersQuery);
  const [params] = useSearchParams();
  const person = params.get('person');
  return person === null ? (
    <Everyone />
  ) : (
    <QueryStatus query={users} loading="Loading the person" failure="The list of people could not be loaded">
      {(list) => <ChosenPerson id={person} everyone={list} />}
    </QueryStatus>
  );
}

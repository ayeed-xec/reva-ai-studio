import { useMutation, useQuery, useQueryClient, type UseQueryResult } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { useRights } from '../../shell/useRights';
import { Button } from '../../ui/Button';
import { Select } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { Tabs } from '../../ui/Tabs';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { AddPersonForm } from './AddPersonForm';
import {
  changeRole,
  clusterAccountsQuery,
  keyHoldersQuery,
  roleAssignmentsQuery,
  setClusterAccess,
  setDisabled,
  studioRolesQuery,
  usersQuery,
  type ClusterAccount,
  type StudioRole,
  type UserSummary,
} from './api';
import { isPersona, personaRoles } from './personas';

function lastSignIn(user: UserSummary) {
  return user.signed_in_at === null ? 'Never signed in' : new Date(user.signed_in_at).toLocaleDateString();
}

function account(accounts: UseQueryResult<ClusterAccount[]>, user: UserSummary) {
  return accounts.data?.find((entry) => entry.user === user.id);
}

function RoleChoice({ user, roles }: { user: UserSummary; roles: readonly StudioRole[] }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const assignments = useQuery(roleAssignmentsQuery);
  const current = user.roles.find((role) => isPersona(role.key));
  const change = useMutation({
    mutationFn: (role: StudioRole) => {
      const held = assignments.data?.find((person) => person.id === user.id)?.assignments ?? [];
      const replaced = held
        .filter((assignment) => assignment.scope === null && assignment.role.id !== role.id)
        .filter((assignment) => isPersona(assignment.role.key))
        .map((assignment) => assignment.id);
      return changeRole(user.id, role.id, replaced);
    },
    onSuccess: async (_, role) => {
      show(`${user.display_name} is now ${role.name}.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: ['people'] });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  return (
    <Select
      aria-label={`Role of ${user.display_name}`}
      value={current?.id ?? ''}
      disabled={assignments.data === undefined || change.isPending || user.disabled_at !== null}
      options={[
        ...(current === undefined ? [{ value: '', label: 'No role yet' }] : []),
        ...roles.map((role) => ({ value: role.id, label: role.name })),
      ]}
      onChange={(event) => {
        const role = roles.find((choice) => choice.id === event.target.value);
        if (role !== undefined) {
          change.mutate(role);
        }
      }}
    />
  );
}

function ClusterSwitch({ user, entry }: { user: UserSummary; entry: ClusterAccount }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const flip = useMutation({
    mutationFn: () => setClusterAccess(user.id, !entry.on),
    onSuccess: async () => {
      show(
        entry.on
          ? `Cluster access is off for ${user.display_name}.`
          : `Cluster access is on for ${user.display_name}. Their Rancher username is ${entry.username ?? ''}.`,
        'ok',
      );
      await queryClient.invalidateQueries({ queryKey: clusterAccountsQuery.queryKey });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  if (entry.username === null) {
    return 'Needs an email address';
  }
  return (
    <Button
      aria-pressed={entry.on}
      aria-label={`Cluster access for ${user.display_name}`}
      disabled={flip.isPending || (user.disabled_at !== null && !entry.on)}
      onClick={() => {
        flip.mutate();
      }}
    >
      {flip.isPending ? 'Changing' : entry.on ? 'On' : 'Off'}
    </Button>
  );
}

function SignInSwitch({ user, entry }: { user: UserSummary; entry: ClusterAccount | undefined }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const disabled = user.disabled_at !== null;
  const flip = useMutation({
    mutationFn: async () => {
      await setDisabled(user.id, !disabled);
      if (!disabled && entry?.on === true) {
        try {
          await setClusterAccess(user.id, false);
        } catch (error) {
          throw new Error(
            `${user.display_name} can no longer sign in, but their cluster account is still on: ${error instanceof Error ? error.message : 'the cluster did not answer.'}`,
            { cause: error },
          );
        }
      }
    },
    onSuccess: () => {
      show(
        disabled
          ? `${user.display_name} can sign in again. Their access keys work again.`
          : `${user.display_name} is disabled. They are signed out and their access keys stop working.`,
        'ok',
      );
    },
    onError: (error) => {
      show(error.message, 'err');
    },
    onSettled: async () => {
      await queryClient.invalidateQueries({ queryKey: ['people'] });
    },
  });
  return (
    <Button
      aria-label={`${disabled ? 'Enable' : 'Disable'} ${user.display_name}`}
      disabled={flip.isPending}
      onClick={() => {
        flip.mutate();
      }}
    >
      {disabled ? 'Enable' : 'Disable'}
    </Button>
  );
}

function PeopleTable({ caption, users }: { caption: string; users: readonly UserSummary[] }) {
  const rights = useRights();
  const managesRoles = rights.everywhere('roles.manage');
  const seesKeys = rights.everywhere('gateway.configure');
  const seesCluster = rights.everywhere('clusterops.read');
  const roles = useQuery({ ...studioRolesQuery, enabled: managesRoles });
  const holders = useQuery({ ...keyHoldersQuery, enabled: seesKeys });
  const accounts = useQuery({ ...clusterAccountsQuery, enabled: seesCluster });
  const choices = personaRoles(roles.data ?? []);
  if (users.length === 0) {
    return <EmptyState title="Nobody has this role" detail="Give someone this role from the All tab." />;
  }
  return (
    <Table
      caption={caption}
      rows={users}
      rowKey={(user) => user.id}
      columns={[
        {
          header: 'Name',
          cell: (user) => (
            <span className="grid">
              <span>{user.display_name}</span>
              <span className="text-xs text-muted">{user.email ?? user.username ?? ''}</span>
            </span>
          ),
        },
        {
          header: 'Role',
          cell: (user) =>
            managesRoles && choices.length > 0 ? (
              <RoleChoice user={user} roles={choices} />
            ) : user.roles.length === 0 ? (
              '—'
            ) : (
              <span className="flex flex-wrap gap-1">
                {user.roles.map((role) => (
                  <Pill key={role.id}>{role.name}</Pill>
                ))}
              </span>
            ),
        },
        { header: 'Classes', cell: (user) => (user.cohorts.length === 0 ? '—' : user.cohorts.join(', ')) },
        { header: 'Last sign-in', cell: lastSignIn },
        ...(seesKeys
          ? [
              {
                header: 'Access key',
                cell: (user: UserSummary) =>
                  holders.data === undefined ? '—' : holders.data.includes(user.id) ? 'Has a key' : 'No key',
              },
            ]
          : []),
        ...(seesCluster
          ? [
              {
                header: 'Cluster access',
                cell: (user: UserSummary) => {
                  const entry = account(accounts, user);
                  if (accounts.isError) {
                    return 'Cluster not reachable';
                  }
                  if (entry === undefined) {
                    return '—';
                  }
                  return rights.everywhere('clusterops.write') ? (
                    <ClusterSwitch user={user} entry={entry} />
                  ) : entry.on ? (
                    'On'
                  ) : (
                    'Off'
                  );
                },
              },
            ]
          : []),
        {
          header: 'Sign-in',
          cell: (user) => (
            <span className="flex items-center gap-2">
              {user.disabled_at === null ? null : <Pill tone="err">Disabled</Pill>}
              {managesRoles ? <SignInSwitch user={user} entry={account(accounts, user)} /> : null}
            </span>
          ),
        },
      ]}
    />
  );
}

function PeopleByRole({ users }: { users: readonly UserSummary[] }) {
  const roles = new Map(users.flatMap((user) => user.roles.map((role) => [role.id, role.name] as const)));
  const byName = [...roles].sort(([, left], [, right]) => left.localeCompare(right));
  return (
    <Tabs
      label="People by role"
      tabs={[
        {
          id: 'all',
          label: `All (${String(users.length)})`,
          panel: <PeopleTable caption="People" users={users} />,
        },
        ...byName.map(([id, name]) => {
          const holders = users.filter((user) => user.roles.some((role) => role.id === id));
          return {
            id,
            label: `${name} (${String(holders.length)})`,
            panel: <PeopleTable caption={`People: ${name}`} users={holders} />,
          };
        }),
      ]}
    />
  );
}

function RoleHelp() {
  const roles = useQuery(studioRolesQuery);
  const described = personaRoles(roles.data ?? []);
  if (described.length === 0) {
    return null;
  }
  return (
    <Panel title="What each role means">
      <dl className="grid gap-2 text-sm md:grid-cols-2">
        {described.map((role) => (
          <div key={role.id}>
            <dt className="font-medium">{role.name}</dt>
            <dd className="text-muted">{role.description}</dd>
          </div>
        ))}
      </dl>
    </Panel>
  );
}

export default function UsersPage() {
  const users = useQuery(usersQuery);
  const rights = useRights();
  const [adding, setAdding] = useState(false);
  const managesRoles = rights.everywhere('roles.manage');
  return (
    <>
      <PageHead
        title="People"
        subtitle="Everyone who can use REVA AI Studio. Change a role, turn cluster access on or off, or disable someone who has left."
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
      <div className="mt-4 grid gap-4">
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
              <PeopleByRole users={list} />
            )
          }
        </QueryStatus>
        {managesRoles ? <RoleHelp /> : null}
      </div>
    </>
  );
}

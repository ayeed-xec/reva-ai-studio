import { useMutation, useQuery, useQueryClient, type UseQueryResult } from '@tanstack/react-query';
import { useState } from 'react';
import { Link, useSearchParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { currentUserQuery, useRights } from '../../shell/useRights';
import { Button } from '../../ui/Button';
import { ConfirmButton, ConfirmDialog } from '../../ui/Dialog';
import { Select } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { MentorDetailsPanel } from './MentorDetails';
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
  setClusterAccess,
  setSignIn,
  studioRolesQuery,
  usersQuery,
  type ClusterAccount,
  type StudioRole,
  type UserSummary,
} from './api';
import { isPersona, personaRoles } from './personas';
import { formatDate } from '../../ui/formatDate';

function lastSignIn(user: UserSummary) {
  return user.signed_in_at === null ? 'Never signed in' : formatDate(user.signed_in_at);
}

function account(accounts: UseQueryResult<ClusterAccount[]>, user: UserSummary) {
  return accounts.data?.find((entry) => entry.user === user.id);
}

interface RoleLock {
  self: string | undefined;
  admins: number;
}

function lockOf(user: UserSummary, current: StudioRole | undefined, lock: RoleLock) {
  if (user.id === lock.self) {
    return 'You cannot change your own role. Ask another administrator.';
  }
  if (current?.key === 'admin' && lock.admins <= 1) {
    return 'The only administrator keeps the Admin role. Make someone else an administrator first.';
  }
  return null;
}

function RoleChoice({ user, roles, lock }: { user: UserSummary; roles: readonly StudioRole[]; lock: RoleLock }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const held = user.roles.find((role) => isPersona(role.key));
  const current = roles.find((role) => role.id === held?.id);
  const [chosen, setChosen] = useState<StudioRole | null>(null);
  const change = useMutation({
    mutationFn: (role: StudioRole) => changeRole(user.id, role.id),
    onSuccess: async (changed, role) => {
      if (changed.cluster === 'failed') {
        show(
          `${user.display_name} is now ${role.name}, but their cluster roles could not be updated: ${changed.detail ?? 'the cluster did not answer.'} Choose their role again to retry.`,
          'err',
        );
      } else {
        show(`${user.display_name} is now ${role.name}.`, 'ok');
      }
      await queryClient.invalidateQueries({ queryKey: ['people'] });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  const locked = lockOf(user, current, lock);
  return (
    <>
      <Select
        aria-label={`Role of ${user.display_name}`}
        value={held?.id ?? ''}
        disabled={change.isPending || user.disabled_at !== null || locked !== null}
        {...(locked === null ? {} : { title: locked })}
        options={[
          ...(held === undefined ? [{ value: '', label: 'No role yet' }] : []),
          ...roles.map((role) => ({ value: role.id, label: role.name })),
        ]}
        onChange={(event) => {
          const role = roles.find((choice) => choice.id === event.target.value);
          if (role !== undefined && role.id !== held?.id) {
            setChosen(role);
          }
        }}
      />
      {chosen === null ? null : (
        <ConfirmDialog
          title={`Make ${user.display_name} ${chosen.name}?`}
          detail={
            <div className="grid gap-2">
              {current === undefined ? null : (
                <p>{`They lose the ${current.name} role: ${current.description}`}</p>
              )}
              <p>{`As ${chosen.name}: ${chosen.description}`}</p>
              <p className="text-muted">If they have cluster access, their cluster roles change to match.</p>
            </div>
          }
          confirm={`Make them ${chosen.name}`}
          busy={change.isPending}
          onConfirm={() => {
            change.mutate(chosen);
            setChosen(null);
          }}
          onClose={() => {
            setChosen(null);
          }}
        />
      )}
    </>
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

function SignInSwitch({ user, self }: { user: UserSummary; self: boolean }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const disabled = user.disabled_at !== null;
  const flip = useMutation({
    mutationFn: () => setSignIn(user.id, !disabled),
    onSuccess: () => {
      show(
        disabled
          ? `${user.display_name} can sign in again. Their access keys work again. Their cluster access stays off until you turn it on.`
          : `${user.display_name} is disabled. They are signed out, their access keys stop working and their cluster access is off.`,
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
  if (disabled) {
    return (
      <Button
        aria-label={`Enable ${user.display_name}`}
        disabled={flip.isPending}
        onClick={() => {
          flip.mutate();
        }}
      >
        Enable
      </Button>
    );
  }
  if (self) {
    return null;
  }
  return (
    <ConfirmButton
      aria-label={`Disable ${user.display_name}`}
      disabled={flip.isPending}
      title={`Disable ${user.display_name}?`}
      detail="They are signed out at once, their access keys stop working and their cluster access is turned off. Their work and records are kept, and you can enable them again later."
      confirm="Disable"
      onConfirm={() => {
        flip.mutate();
      }}
    >
      Disable
    </ConfirmButton>
  );
}

function PeopleTable({
  caption,
  users,
  everyone,
}: {
  caption: string;
  users: readonly UserSummary[];
  everyone: readonly UserSummary[];
}) {
  const rights = useRights();
  const me = useQuery(currentUserQuery).data;
  const lock: RoleLock = {
    self: me?.id,
    admins: everyone.filter((person) => person.disabled_at === null && person.roles.some((role) => role.key === 'admin'))
      .length,
  };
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
              <RoleChoice user={user} roles={choices} lock={lock} />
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
            <span className="flex flex-wrap items-center justify-end gap-2 sm:justify-start">
              {user.disabled_at === null ? null : <Pill tone="err">Disabled</Pill>}
              {managesRoles ? <SignInSwitch user={user} self={user.id === me?.id} /> : null}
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
          panel: <PeopleTable caption="People" users={users} everyone={users} />,
        },
        ...byName.map(([id, name]) => {
          const holders = users.filter((user) => user.roles.some((role) => role.id === id));
          return {
            id,
            label: `${name} (${String(holders.length)})`,
            panel: <PeopleTable caption={`People: ${name}`} users={holders} everyone={users} />,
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
      <dl className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,16rem),1fr))] gap-x-6 gap-y-2 text-sm">
        {described.map((role) => (
          <div key={role.id}>
            <dt className="font-medium">{role.name}</dt>
            <dd className="break-words text-muted">{role.description}</dd>
          </div>
        ))}
      </dl>
    </Panel>
  );
}

export default function UsersPage() {
  const users = useQuery(usersQuery);
  const rights = useRights();
  const [params] = useSearchParams();
  const person = params.get('person');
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
            ) : person === null ? (
              <PeopleByRole users={list} />
            ) : (
              <div className="grid gap-2">
                <Link to="/admin/users" className="text-sm text-action">
                  Show everyone
                </Link>
                <PeopleTable caption="The chosen person" users={list.filter((user) => user.id === person)} everyone={list} />
              </div>
            )
          }
        </QueryStatus>
        {managesRoles && users.data !== undefined ? <MentorDetailsPanel users={users.data} /> : null}
        {managesRoles ? <RoleHelp /> : null}
      </div>
    </>
  );
}

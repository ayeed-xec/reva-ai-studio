import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { StudioApiError } from '../../api/client';
import { useRights } from '../../shell/useRights';
import { Button, ButtonLink } from '../../ui/Button';
import { ConfirmButton, ConfirmDialog } from '../../ui/Dialog';
import { Select } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { SettingRow } from '../../ui/SettingRow';
import { useToasts } from '../../ui/toasts';
import {
  changeRole,
  clusterAccountsQuery,
  keyHoldersQuery,
  setClusterAccess,
  setSignIn,
  studioRolesQuery,
  type ClusterAccount,
  type StudioRole,
  type UserSummary,
} from './api';
import { contactOf, lastSignIn } from './person';
import { isPersona, personaRoles } from './personas';
import { StaffDetailsForm } from './StaffDetailsForm';

export interface RoleLock {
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
  return (
    <Button
      aria-label={`Turn cluster access ${entry.on ? 'off' : 'on'} for ${user.display_name}`}
      disabled={flip.isPending || (user.disabled_at !== null && !entry.on)}
      onClick={() => {
        flip.mutate();
      }}
    >
      {flip.isPending ? 'Changing' : entry.on ? 'Turn off' : 'Turn on'}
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

function RoleRow({ user, lock }: { user: UserSummary; lock: RoleLock }) {
  const managesRoles = useRights().everywhere('roles.manage');
  const choices = personaRoles(useQuery({ ...studioRolesQuery, enabled: managesRoles }).data ?? []);
  const held = choices.find((role) => user.roles.some((own) => own.id === role.id));
  const reason = managesRoles ? lockOf(user, held, lock) : null;
  return (
    <SettingRow title="Role" detail={reason ?? held?.description}>
      {managesRoles && choices.length > 0 ? (
        <div className="w-full">
          <RoleChoice user={user} roles={choices} lock={lock} />
        </div>
      ) : user.roles.length === 0 ? (
        <span className="text-sm text-muted">No role yet</span>
      ) : (
        <span className="flex flex-wrap gap-1.5">
          {user.roles.map((role) => (
            <Pill key={role.id}>{role.name}</Pill>
          ))}
        </span>
      )}
    </SettingRow>
  );
}

function ClusterRow({ user }: { user: UserSummary }) {
  const rights = useRights();
  const accounts = useQuery(clusterAccountsQuery);
  const entry = accounts.data?.find((candidate) => candidate.user === user.id);
  const state = accounts.isError
    ? accounts.error instanceof StudioApiError && accounts.error.status === 404
      ? 'The cluster console is not in use here.'
      : 'Cluster not reachable. Try again later.'
    : accounts.isPending
      ? 'Loading'
      : entry === undefined
        ? 'No cluster account.'
        : entry.username === null
          ? 'Needs an email address first.'
          : entry.on
            ? `On. Their Rancher username is ${entry.username}.`
            : 'Off';
  return (
    <SettingRow title="Cluster access" detail={state}>
      {entry === undefined || entry.username === null || !rights.everywhere('clusterops.write') ? null : (
        <ClusterSwitch user={user} entry={entry} />
      )}
    </SettingRow>
  );
}

function KeyRow({ user }: { user: UserSummary }) {
  const holders = useQuery(keyHoldersQuery);
  return (
    <SettingRow title="Access key" detail="Lets their own code use the AI models.">
      <span className="text-sm text-text">
        {holders.data === undefined ? 'Not known' : holders.data.includes(user.id) ? 'Has a key' : 'No key'}
      </span>
    </SettingRow>
  );
}

function SignInRow({ user, self }: { user: UserSummary; self: boolean }) {
  const managesRoles = useRights().everywhere('roles.manage');
  return (
    <SettingRow
      title="Sign-in"
      detail={user.disabled_at === null ? `Last sign-in: ${lastSignIn(user)}` : 'They cannot sign in. Their work and records are kept.'}
    >
      {managesRoles ? <SignInSwitch user={user} self={self} /> : null}
    </SettingRow>
  );
}

export function PersonView({ user, lock }: { user: UserSummary; lock: RoleLock }) {
  const rights = useRights();
  const teaches = user.roles.some((role) => role.key === 'faculty');
  return (
    <>
      <PageHead
        title={user.display_name}
        subtitle={contactOf(user)}
        actions={
          <>
            {user.disabled_at === null ? null : <Pill tone="err">Disabled</Pill>}
            <ButtonLink to="/admin/users">All people</ButtonLink>
          </>
        }
      />
      <Panel title="Role and access">
        <div className="-my-2 divide-y divide-line/70">
          <RoleRow user={user} lock={lock} />
          <SettingRow title="Batches">
            <span className="text-sm text-text md:text-right">
              {user.cohorts.length === 0 ? 'Not in a batch' : user.cohorts.join(', ')}
            </span>
          </SettingRow>
          {rights.everywhere('gateway.configure') ? <KeyRow user={user} /> : null}
          {rights.everywhere('clusterops.read') ? <ClusterRow user={user} /> : null}
          <SignInRow user={user} self={user.id === lock.self} />
        </div>
      </Panel>
      {teaches && rights.everywhere('roles.manage') ? <StaffDetailsForm user={user.id} name={user.display_name} /> : null}
    </>
  );
}

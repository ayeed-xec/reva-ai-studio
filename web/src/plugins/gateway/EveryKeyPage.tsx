import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { ReasonDialog } from '../../ui/Dialog';
import { Select, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { formatDate } from '../../ui/formatDate';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { accessKeysQuery } from './api';
import {
  everyKeyQuery,
  everyKeyScope,
  keyStateLabels,
  keyStates,
  revokeAnyKey,
  type AccessKeyState,
  type HeldAccessKey,
} from './keysApi';
import { RowAction, TwoLines } from './UsageViews';
import { tokens } from './usageApi';

type Shown = AccessKeyState | 'any';

const stateTones: Record<AccessKeyState, PillTone> = { active: 'ok', expired: 'neutral', revoked: 'err' };

const shownOptions: readonly { value: Shown; label: string }[] = [
  { value: 'active', label: 'Working keys' },
  { value: 'expired', label: 'Expired keys' },
  { value: 'revoked', label: 'Revoked keys' },
  { value: 'any', label: 'Every key' },
];

function ownerName({ owner }: HeldAccessKey) {
  return owner.display_name ?? owner.email ?? 'Someone no longer in the studio';
}

function matches(key: HeldAccessKey, words: string) {
  const text = [key.name, key.owner.display_name, key.owner.email, key.owner.role_name]
    .filter((part) => part !== null)
    .join(' ')
    .toLowerCase();
  return text.includes(words.trim().toLowerCase());
}

function ending(key: HeldAccessKey) {
  if (key.revoked_at === null) {
    return null;
  }
  const by = key.revoked_by === null ? '' : ` by ${key.revoked_by}`;
  const why = key.revoke_reason === null ? '.' : `: ${key.revoke_reason}`;
  return `Revoked on ${formatDate(key.revoked_at)}${by}${why}`;
}

const expiryWords: Record<AccessKeyState, string> = { active: 'Until', expired: 'Ended', revoked: 'Was until' };

function holder(key: HeldAccessKey) {
  const { display_name: name, email, role_name: role, disabled } = key.owner;
  return (
    <span className="flex min-w-0 flex-col gap-0.5">
      <span className="text-ink">{ownerName(key)}</span>
      <span className="text-xs text-muted">{role ?? 'No role'}</span>
      {name !== null && email !== null ? <span className="text-xs break-all text-muted">{email}</span> : null}
      {disabled ? <span className="text-xs font-medium text-err">Account disabled</span> : null}
    </span>
  );
}

function isState(value: string): value is AccessKeyState {
  return keyStates.some((state) => state === value);
}

export default function EveryKeyPage() {
  const [shown, setShown] = useState<Shown>('active');
  const [words, setWords] = useState('');
  const [chosen, setChosen] = useState<HeldAccessKey | null>(null);
  const keys = useQuery(everyKeyQuery(shown === 'any' ? undefined : shown));
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const revoking = useMutation({
    mutationFn: ({ key, reason }: { key: HeldAccessKey; reason: string }) => revokeAnyKey(key.id, reason),
    onSuccess: (_done, { key }) => {
      setChosen(null);
      void queryClient.invalidateQueries(everyKeyScope);
      void queryClient.invalidateQueries({ queryKey: accessKeysQuery.queryKey });
      show(`Revoked "${key.name}" of ${ownerName(key)}. Anything still using it stops working now.`, 'ok');
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });

  return (
    <>
      <PageHead
        title="Everyone's access keys"
        subtitle="Who holds each key and how much it is used. The keys themselves are never shown."
      />
      <div className="flex flex-wrap items-center gap-3">
        <div className="w-full sm:w-48">
          <Select
            aria-label="Show"
            value={shown}
            options={shownOptions}
            onChange={(event) => {
              setShown(isState(event.target.value) ? event.target.value : 'any');
            }}
          />
        </div>
        <div className="w-full sm:w-80">
          <TextInput
            aria-label="Find a key or a person"
            placeholder="Find a key or a person"
            type="search"
            value={words}
            onChange={(event) => {
              setWords(event.target.value);
            }}
          />
        </div>
      </div>
        <QueryStatus query={keys} loading="Loading access keys" failure="The access keys could not be loaded">
          {(held) => {
            const rows = held.keys.filter((key) => matches(key, words));
            if (rows.length === 0) {
              return (
                <EmptyState
                  title="No access keys to show"
                  detail={
                    held.keys.length === 0
                      ? 'Nobody holds a key of this kind. Choose another kind under Show.'
                      : 'No key or person matches what you typed. Clear the box to see them all.'
                  }
                />
              );
            }
            return (
              <div className="flex flex-col gap-3">
                <Table
                  caption="Everyone's access keys"
                  rows={rows}
                  rowKey={(key) => key.id}
                  detail={ending}
                  columns={[
                    {
                      header: 'Key',
                      cell: (key) => (
                        <TwoLines
                          main={<span className="font-medium">{key.name}</span>}
                          more={`Created ${formatDate(key.created_at)}`}
                        />
                      ),
                    },
                    { header: 'Held by', cell: holder },
                    {
                      header: 'Last used',
                      cell: (key) => (key.last_used_at === null ? 'Never used' : formatDate(key.last_used_at)),
                    },
                    {
                      header: 'Tokens used',
                      numeric: true,
                      cell: (key) => (
                        <TwoLines
                          main={tokens(key.usage.input_tokens + key.usage.output_tokens)}
                          more={`${tokens(key.usage.requests)} ${key.usage.requests === 1 ? 'request' : 'requests'}`}
                        />
                      ),
                    },
                    {
                      header: 'State',
                      cell: (key) => (
                        <span className="flex flex-col items-start gap-1 max-sm:items-end">
                          <Pill tone={stateTones[key.state]}>{keyStateLabels[key.state]}</Pill>
                          <span className="text-xs whitespace-nowrap text-muted">{`${expiryWords[key.state]} ${formatDate(key.expires_at)}`}</span>
                        </span>
                      ),
                    },
                    {
                      header: 'Action',
                      numeric: true,
                      cell: (key) =>
                        key.state === 'active' ? (
                          <RowAction>
                            <Button
                              size="sm"
                              aria-label={`Revoke ${key.name} of ${ownerName(key)}`}
                              onClick={() => {
                                setChosen(key);
                              }}
                            >
                              Revoke
                            </Button>
                          </RowAction>
                        ) : null,
                    },
                  ]}
                />
                {held.truncated ? (
                  <p className="text-sm text-muted">
                    Only the newest keys are listed. Choose a kind under Show to narrow the list.
                  </p>
                ) : null}
              </div>
            );
          }}
        </QueryStatus>
      {chosen === null ? null : (
        <ReasonDialog
          title={`Revoke "${chosen.name}"?`}
          detail={`This key of ${ownerName(chosen)} stops working at once and cannot be turned back on. They can create a new one.`}
          label="Why are you revoking it?"
          hint="Kept with the key and written to the audit log."
          confirm="Revoke the key"
          busy={revoking.isPending}
          onConfirm={(reason) => {
            revoking.mutate({ key: chosen, reason });
          }}
          onClose={() => {
            setChosen(null);
          }}
        />
      )}
    </>
  );
}

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useId, useState, type FormEvent, type ReactNode } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Field, Select, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import {
  deleteLabCaps,
  deletePersonalCaps,
  directoryQuery,
  labCapsQuery,
  labChoicesQuery,
  personalCapsQuery,
  priorities,
  priorityLabels,
  saveLabCaps,
  savePersonalCaps,
  type Caps,
  type LabCaps,
  type Priority,
} from './api';
import { NumberField } from './NumberField';
import { RowAction, TwoLines } from './UsageViews';
import { tokens } from './usageApi';

const startingCaps: Caps = { prompt_tokens: 512, completion_tokens: 128 };
const labClasses = priorities.filter((priority) => priority !== 'playground');

export function NothingYet({ title, detail }: { title: string; detail: string }) {
  return (
    <div className="flex flex-col gap-1 px-6 pt-1 pb-4">
      <h3 className="text-base font-medium text-ink">{title}</h3>
      <p className="max-w-[60ch] text-sm text-muted">{detail}</p>
    </div>
  );
}

function AddCaps({ label, children }: { label: string; children: ReactNode }) {
  return (
    <details className="px-6 pt-2 pb-4">
      <summary className="cursor-pointer text-sm font-medium text-ink">{label}</summary>
      <div className="mt-5">{children}</div>
    </details>
  );
}

function CapsFields({ caps, onChange }: { caps: Caps; onChange: (caps: Caps) => void }) {
  return (
    <>
      <NumberField
        label="Prompt cap (tokens)"
        value={caps.prompt_tokens}
        onChange={(value) => {
          onChange({ ...caps, prompt_tokens: value });
        }}
      />
      <NumberField
        label="Answer cap (tokens)"
        value={caps.completion_tokens}
        onChange={(value) => {
          onChange({ ...caps, completion_tokens: value });
        }}
      />
    </>
  );
}

function CapsLine({ caps }: { caps: Caps }) {
  return <TwoLines main={`${tokens(caps.prompt_tokens)} prompt`} more={`${tokens(caps.completion_tokens)} answer`} />;
}

function useCapsChange<T>(save: (value: T) => Promise<unknown>, queryKey: readonly unknown[], saved: string) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  return useMutation({
    mutationFn: save,
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey });
      show(saved, 'ok');
    },
  });
}

function RemovalFailure({ error }: { error: Error | null }) {
  return error === null ? null : (
    <p role="alert" className="px-6 pt-3 text-sm font-medium text-err">
      {error.message}
    </p>
  );
}

function LabCapsForm() {
  const [draft, setDraft] = useState<LabCaps>({ lab_id: '', priority: 'live_class', caps: startingCaps });
  const labs = useQuery(labChoicesQuery).data ?? [];
  const listId = useId();
  const saving = useCapsChange(saveLabCaps, labCapsQuery.queryKey, `Saved the caps for ${draft.lab_id}.`);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    saving.mutate({ ...draft, lab_id: draft.lab_id.trim() });
  }

  return (
    <form aria-label="Set caps for a lab" onSubmit={submit} className="flex flex-col gap-5">
      <div className="grid gap-x-4 gap-y-5 sm:grid-cols-2">
        <Field label="Lab id" hint="Start typing to choose a lab, for example g09-sentiment">
          {(control) => (
            <TextInput
              {...control}
              list={listId}
              autoComplete="off"
              value={draft.lab_id}
              onChange={(event) => {
                setDraft({ ...draft, lab_id: event.target.value });
              }}
            />
          )}
        </Field>
        <datalist id={listId}>
          {labs.map((lab) => (
            <option key={lab.slug} value={lab.slug}>
              {lab.title}
            </option>
          ))}
        </datalist>
        <Field label="Class">
          {(control) => (
            <Select
              {...control}
              value={draft.priority}
              options={labClasses.map((priority) => ({ value: priority, label: priorityLabels[priority] }))}
              onChange={(event) => {
                setDraft({ ...draft, priority: event.target.value as Priority });
              }}
            />
          )}
        </Field>
        <CapsFields
          caps={draft.caps}
          onChange={(caps) => {
            setDraft({ ...draft, caps });
          }}
        />
      </div>
      {saving.isError ? (
        <p role="alert" className="text-sm font-medium text-err">
          {saving.error.message}
        </p>
      ) : null}
      <div className="flex justify-end">
        <Button type="submit" disabled={saving.isPending || draft.lab_id.trim() === ''}>
          Save lab caps
        </Button>
      </div>
    </form>
  );
}

export function LabCapsPanel() {
  const labs = useQuery(labCapsQuery);
  const removing = useCapsChange(deleteLabCaps, labCapsQuery.queryKey, 'The lab uses the default caps again.');
  return (
    <Panel title="Lab caps" flush>
        <QueryStatus query={labs} loading="Loading the lab caps" failure="The lab caps could not be loaded">
          {(list) =>
            list.length === 0 ? (
              <NothingYet
                title="No lab has caps of its own"
                detail="Labs use the default caps and run as graded work. Give a lab its own to make it a live class or change its caps."
              />
            ) : (
              <Table
                caption="Labs with caps of their own"
                rows={list}
                rowKey={(lab) => lab.lab_id}
                columns={[
                  {
                    header: 'Lab',
                    cell: (lab) => (
                      <TwoLines
                        main={<span className="font-mono">{lab.lab_id}</span>}
                        more={priorityLabels[lab.priority]}
                      />
                    ),
                  },
                  { header: 'Caps (tokens)', cell: (lab) => <CapsLine caps={lab.caps} /> },
                  {
                    header: 'Action',
                    numeric: true,
                    cell: (lab) => (
                      <RowAction>
                        <ConfirmButton
                          size="sm"
                          aria-label={`Use the default caps for ${lab.lab_id}`}
                          title={`Use the default caps for ${lab.lab_id}?`}
                          detail="Its own caps and class are removed. The lab uses the default caps and runs as graded work."
                          confirm="Use defaults"
                          disabled={removing.isPending}
                          onConfirm={() => {
                            removing.mutate(lab.lab_id);
                          }}
                        >
                          Use defaults
                        </ConfirmButton>
                      </RowAction>
                    ),
                  },
                ]}
              />
            )
          }
        </QueryStatus>
      <RemovalFailure error={removing.error} />
      <AddCaps label="Set caps for a lab">
        <LabCapsForm />
      </AddCaps>
    </Panel>
  );
}

function PersonalCapsForm({ people }: { people: readonly { id: string; display_name: string }[] }) {
  const [user, setUser] = useState(people[0]?.id ?? '');
  const [caps, setCaps] = useState(startingCaps);
  const [reason, setReason] = useState('');
  const name = people.find((person) => person.id === user)?.display_name ?? 'this person';
  const saving = useCapsChange(savePersonalCaps, personalCapsQuery.queryKey, `Saved personal caps for ${name}.`);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    saving.mutate({ user_id: user, caps, reason: reason.trim() });
  }

  return (
    <form aria-label="Set caps for a person" onSubmit={submit} className="flex flex-col gap-5">
      <div className="grid gap-x-4 gap-y-5 sm:grid-cols-2">
        <Field label="Person">
          {(control) => (
            <Select
              {...control}
              value={user}
              options={people.map((person) => ({ value: person.id, label: person.display_name }))}
              onChange={(event) => {
                setUser(event.target.value);
              }}
            />
          )}
        </Field>
        <CapsFields caps={caps} onChange={setCaps} />
        <Field label="Reason" hint="For example an exam adjustment">
          {(control) => (
            <TextInput
              {...control}
              value={reason}
              onChange={(event) => {
                setReason(event.target.value);
              }}
            />
          )}
        </Field>
      </div>
      {saving.isError ? (
        <p role="alert" className="text-sm font-medium text-err">
          {saving.error.message}
        </p>
      ) : null}
      <div className="flex justify-end">
        <Button type="submit" disabled={saving.isPending || user === '' || reason.trim() === ''}>
          Save personal caps
        </Button>
      </div>
    </form>
  );
}

export function PersonalCapsPanel() {
  const personal = useQuery(personalCapsQuery);
  const directory = useQuery(directoryQuery);
  const removing = useCapsChange(deletePersonalCaps, personalCapsQuery.queryKey, "The person uses their lab's caps again.");
  const nameOf = (id: string) => directory.data?.find((person) => person.id === id)?.display_name ?? id;
  return (
    <Panel title="Personal caps" flush>
        <QueryStatus query={personal} loading="Loading the personal caps" failure="The personal caps could not be loaded">
          {(list) =>
            list.length === 0 ? (
              <NothingYet
                title="Nobody has caps of their own"
                detail="Personal caps replace the lab limits for one person, for example for an exam adjustment."
              />
            ) : (
              <Table
                caption="People with caps of their own"
                rows={list}
                rowKey={(row) => row.user_id}
                columns={[
                  { header: 'Person', cell: (row) => <TwoLines main={nameOf(row.user_id)} more={row.reason} /> },
                  { header: 'Caps (tokens)', cell: (row) => <CapsLine caps={row.caps} /> },
                  {
                    header: 'Action',
                    numeric: true,
                    cell: (row) => (
                      <RowAction>
                        <ConfirmButton
                          size="sm"
                          danger
                          aria-label={`Remove the personal caps of ${nameOf(row.user_id)}`}
                          title={`Remove the personal caps of ${nameOf(row.user_id)}?`}
                          detail="This person goes back to the caps of each lab."
                          confirm="Remove caps"
                          disabled={removing.isPending}
                          onConfirm={() => {
                            removing.mutate(row.user_id);
                          }}
                        >
                          Remove
                        </ConfirmButton>
                      </RowAction>
                    ),
                  },
                ]}
              />
            )
          }
        </QueryStatus>
      <RemovalFailure error={removing.error} />
      <AddCaps label="Set caps for a person">
        <QueryStatus query={directory} loading="Loading the people" failure="The list of people could not be loaded">
          {(people) => <PersonalCapsForm people={people} />}
        </QueryStatus>
      </AddCaps>
    </Panel>
  );
}

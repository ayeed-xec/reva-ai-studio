import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import {
  deleteLabCaps,
  deletePersonalCaps,
  directoryQuery,
  labCapsQuery,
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

const startingCaps: Caps = { prompt_tokens: 512, completion_tokens: 128 };
const labClasses = priorities.filter((priority) => priority !== 'playground');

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

function LabCapsForm() {
  const [draft, setDraft] = useState<LabCaps>({ lab_id: '', priority: 'live_class', caps: startingCaps });
  const saving = useCapsChange(saveLabCaps, labCapsQuery.queryKey, `Saved the caps for ${draft.lab_id}.`);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    saving.mutate({ ...draft, lab_id: draft.lab_id.trim() });
  }

  return (
    <form aria-label="Set caps for a lab" onSubmit={submit} className="flex flex-col gap-3">
      <div className="grid grid-cols-[repeat(auto-fit,minmax(160px,1fr))] gap-3">
        <Field label="Lab id" hint="For example g09-sentiment">
          {(control) => (
            <TextInput
              {...control}
              value={draft.lab_id}
              onChange={(event) => {
                setDraft({ ...draft, lab_id: event.target.value });
              }}
            />
          )}
        </Field>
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
      <div>
        <Button type="submit" variant="primary" disabled={saving.isPending || draft.lab_id.trim() === ''}>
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
    <Panel title="Lab caps">
      <div className="flex flex-col gap-4">
        <QueryStatus query={labs} loading="Loading the lab caps" failure="The lab caps could not be loaded">
          {(list) =>
            list.length === 0 ? (
              <EmptyState
                title="No lab has caps of its own"
                detail="Labs use the default caps and run as graded work. Add a lab below to make it a live class or change its caps."
              />
            ) : (
              <Table
                caption="Labs with caps of their own"
                rows={list}
                rowKey={(lab) => lab.lab_id}
                columns={[
                  { header: 'Lab', cell: (lab) => <span className="font-mono">{lab.lab_id}</span> },
                  { header: 'Class', cell: (lab) => priorityLabels[lab.priority] },
                  { header: 'Prompt cap', numeric: true, cell: (lab) => lab.caps.prompt_tokens },
                  { header: 'Answer cap', numeric: true, cell: (lab) => lab.caps.completion_tokens },
                  {
                    header: 'Change',
                    cell: (lab) => (
                      <Button
                        aria-label={`Use the default caps for ${lab.lab_id}`}
                        onClick={() => {
                          removing.mutate(lab.lab_id);
                        }}
                      >
                        Use defaults
                      </Button>
                    ),
                  },
                ]}
              />
            )
          }
        </QueryStatus>
        <LabCapsForm />
      </div>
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
    <form aria-label="Set caps for a person" onSubmit={submit} className="flex flex-col gap-3">
      <div className="grid grid-cols-[repeat(auto-fit,minmax(160px,1fr))] gap-3">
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
      <div>
        <Button type="submit" variant="primary" disabled={saving.isPending || user === '' || reason.trim() === ''}>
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
    <Panel title="Personal caps">
      <div className="flex flex-col gap-4">
        <QueryStatus query={personal} loading="Loading the personal caps" failure="The personal caps could not be loaded">
          {(list) =>
            list.length === 0 ? (
              <EmptyState
                title="Nobody has caps of their own"
                detail="Personal caps replace the lab and playground caps for one person, for example for an exam adjustment."
              />
            ) : (
              <Table
                caption="People with caps of their own"
                rows={list}
                rowKey={(row) => row.user_id}
                columns={[
                  { header: 'Person', cell: (row) => nameOf(row.user_id) },
                  { header: 'Prompt cap', numeric: true, cell: (row) => row.caps.prompt_tokens },
                  { header: 'Answer cap', numeric: true, cell: (row) => row.caps.completion_tokens },
                  { header: 'Reason', cell: (row) => row.reason },
                  {
                    header: 'Change',
                    cell: (row) => (
                      <Button
                        aria-label={`Remove the personal caps of ${nameOf(row.user_id)}`}
                        onClick={() => {
                          removing.mutate(row.user_id);
                        }}
                      >
                        Remove
                      </Button>
                    ),
                  },
                ]}
              />
            )
          }
        </QueryStatus>
        <QueryStatus query={directory} loading="Loading the people" failure="The list of people could not be loaded">
          {(people) => <PersonalCapsForm people={people} />}
        </QueryStatus>
      </div>
    </Panel>
  );
}

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import { classSlotsQuery, createClassSlot, type BatchChoice } from './api';
import { batchName, describeSlot, formatPeriod, fromLocalInput, isRunning, nextFullHour, toLocalInput } from './labels';
import { useBatchChoices, useManagesBatches } from './useLabRights';

const twoHours = 2 * 60 * 60 * 1000;

function NewClassSessionForm({ batches }: { batches: readonly BatchChoice[] }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const [name, setName] = useState('');
  const [chosen, setChosen] = useState('');
  const [startsAt, setStartsAt] = useState(() => toLocalInput(nextFullHour(new Date())));
  const [endsAt, setEndsAt] = useState(() => toLocalInput(new Date(nextFullHour(new Date()).getTime() + twoHours)));
  const batchId = chosen !== '' ? chosen : batches.length === 1 ? (batches[0]?.id ?? '') : '';
  const create = useMutation({
    mutationFn: () =>
      createClassSlot({
        name: name.trim(),
        cohort_id: batchId,
        starts_at: fromLocalInput(startsAt),
        ends_at: fromLocalInput(endsAt),
      }),
    onSuccess: async (slot) => {
      show(`Added class session ${describeSlot(slot)}.`, 'ok');
      setName('');
      await queryClient.invalidateQueries({ queryKey: classSlotsQuery.queryKey });
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    create.mutate();
  }

  function moveStart(value: string) {
    setStartsAt(value);
    if (value !== '') {
      setEndsAt(toLocalInput(new Date(new Date(value).getTime() + twoHours)));
    }
  }

  return (
    <form aria-label="New class session" onSubmit={submit} className="flex flex-col gap-3 border-t border-line p-4">
      <div className="grid gap-3 sm:grid-cols-2">
        <Field label="Batch">
          {(control) => (
            <Select
              {...control}
              required
              value={batchId}
              onChange={(event) => {
                setChosen(event.target.value);
              }}
              options={[{ value: '', label: 'Choose a batch' }, ...batches.map((item) => ({ value: item.id, label: item.name }))]}
            />
          )}
        </Field>
        <Field label="Session name" hint="Such as Y3 Batch 1, Thursday lab.">
          {(control) => (
            <TextInput
              {...control}
              required
              value={name}
              onChange={(event) => {
                setName(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Starts" hint="In your local time.">
          {(control) => (
            <TextInput
              {...control}
              required
              type="datetime-local"
              value={startsAt}
              onChange={(event) => {
                moveStart(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Ends" hint="Two hours after the start unless you change it.">
          {(control) => (
            <TextInput
              {...control}
              required
              type="datetime-local"
              value={endsAt}
              onChange={(event) => {
                setEndsAt(event.target.value);
              }}
            />
          )}
        </Field>
      </div>
      {create.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {create.error.message}
        </p>
      )}
      <div>
        <Button type="submit" disabled={create.isPending}>
          {create.isPending ? 'Adding the class session' : 'Add class session'}
        </Button>
      </div>
    </form>
  );
}

function UpcomingSessions({ batches }: { batches: BatchChoice[] }) {
  const slots = useQuery(classSlotsQuery);
  const names = new Map(batches.map((batch) => [batch.id, batch.name]));
  const now = new Date();
  return (
    <div className="p-4">
      <QueryStatus query={slots} loading="Loading class sessions" failure="Class sessions could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <p className="text-sm text-muted">
              No class sessions are coming up. Add one below if students will run a lab together in class.
            </p>
          ) : (
            <Table
              caption="Upcoming class sessions"
              rows={list}
              rowKey={(slot) => slot.id}
              columns={[
                { header: 'Session', cell: (slot) => slot.name },
                { header: 'When', cell: (slot) => formatPeriod(slot.starts_at, slot.ends_at) },
                { header: 'Batch', cell: (slot) => batchName(names, slot.cohort_id) },
                {
                  header: 'Live view',
                  cell: (slot) =>
                    isRunning(slot, now) ? (
                      <ButtonLink to={`/teaching/class-sessions/${slot.id}/live`} aria-label={`Open live view of ${slot.name}`}>
                        Open live view
                      </ButtonLink>
                    ) : (
                      <span className="text-muted">Opens when the session starts</span>
                    ),
                },
              ]}
            />
          )
        }
      </QueryStatus>
    </div>
  );
}

export function ClassSlotsPanel() {
  const batches = useBatchChoices();
  const managesBatches = useManagesBatches();
  return (
    <Panel title="Class sessions" flush>
      <QueryStatus query={batches} loading="Loading your batches" failure="Your batches could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <p className="p-4 text-sm text-muted">
              {managesBatches
                ? 'No batches exist yet, so there is nothing to schedule. Create a batch on the Batches page first.'
                : 'You do not teach any batch yet, so there is nothing to schedule. The AI Lab administrators add you to your batches.'}
            </p>
          ) : (
            <>
              <UpcomingSessions batches={list} />
              <NewClassSessionForm batches={list} />
            </>
          )
        }
      </QueryStatus>
    </Panel>
  );
}

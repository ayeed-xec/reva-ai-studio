import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import { classSlotsQuery, createClassSlot } from './api';
import { describeSlot, formatPeriod, fromLocalInput } from './labels';

function NewClassSlotForm() {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const [name, setName] = useState('');
  const [cohort, setCohort] = useState('');
  const [startsAt, setStartsAt] = useState('');
  const [endsAt, setEndsAt] = useState('');
  const create = useMutation({
    mutationFn: () =>
      createClassSlot({
        name: name.trim(),
        cohort_id: cohort.trim(),
        starts_at: fromLocalInput(startsAt),
        ends_at: fromLocalInput(endsAt),
      }),
    onSuccess: async (slot) => {
      show(`Added class slot ${describeSlot(slot)}.`, 'ok');
      setName('');
      await queryClient.invalidateQueries({ queryKey: classSlotsQuery.queryKey });
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    create.mutate();
  }

  const fields: { label: string; value: string; set: (value: string) => void; type: string; hint: string }[] = [
    { label: 'Class name', value: name, set: setName, type: 'text', hint: 'Such as Y3 Batch 1, Thursday lab.' },
    { label: 'Cohort id', value: cohort, set: setCohort, type: 'text', hint: 'The id of the cohort that meets in this slot.' },
    { label: 'Starts', value: startsAt, set: setStartsAt, type: 'datetime-local', hint: 'In your local time.' },
    { label: 'Ends', value: endsAt, set: setEndsAt, type: 'datetime-local', hint: 'After the start, on the same day.' },
  ];

  return (
    <form aria-label="New class slot" onSubmit={submit} className="flex flex-col gap-3 border-t border-line p-4">
      <div className="grid gap-3 sm:grid-cols-2">
        {fields.map((field) => (
          <Field key={field.label} label={field.label} hint={field.hint}>
            {(control) => (
              <TextInput
                {...control}
                required
                type={field.type}
                value={field.value}
                onChange={(event) => {
                  field.set(event.target.value);
                }}
              />
            )}
          </Field>
        ))}
      </div>
      {create.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {create.error.message}
        </p>
      )}
      <div>
        <Button type="submit" disabled={create.isPending}>
          {create.isPending ? 'Adding the class slot' : 'Add class slot'}
        </Button>
      </div>
    </form>
  );
}

export function ClassSlotsPanel() {
  const slots = useQuery(classSlotsQuery);
  return (
    <Panel title="Class slots" flush>
      <div className="p-4">
        <QueryStatus query={slots} loading="Loading class slots" failure="Class slots could not be loaded">
          {(list) =>
            list.length === 0 ? (
              <p className="text-sm text-muted">No class slots are coming up. Add one to publish a lab into it.</p>
            ) : (
              <Table
                caption="Upcoming class slots"
                rows={list}
                rowKey={(slot) => slot.id}
                columns={[
                  { header: 'Class', cell: (slot) => slot.name },
                  { header: 'When', cell: (slot) => formatPeriod(slot.starts_at, slot.ends_at) },
                  { header: 'Cohort', cell: (slot) => <span className="font-mono text-xs">{slot.cohort_id}</span> },
                ]}
              />
            )
          }
        </QueryStatus>
      </div>
      <NewClassSlotForm />
    </Panel>
  );
}

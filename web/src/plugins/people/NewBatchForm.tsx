import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useEffect, useRef, useState, type FormEvent } from 'react';
import { useNavigate } from 'react-router';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import { cohortsQuery, createCohort } from './api';

const years = [1, 2, 3, 4, 5].map((year) => ({ value: String(year), label: `Year ${String(year)}` }));

export function NewBatchForm({ onClose }: { onClose: () => void }) {
  const form = useRef<HTMLFormElement>(null);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const show = useToasts((state) => state.show);
  const [name, setName] = useState('');
  const [programme, setProgramme] = useState('');
  const [year, setYear] = useState('1');
  const create = useMutation({
    mutationFn: () => createCohort({
        name: name.trim(),
        year_of_study: Number(year),
        ...(programme.trim() === '' ? {} : { programme: programme.trim() }),
      }),
    onSuccess: async (cohort) => {
      await queryClient.invalidateQueries({ queryKey: cohortsQuery.queryKey });
      show(`Created ${cohort.name}. Import its class list next.`, 'ok');
      await navigate(`/admin/batches/${cohort.id}`);
    },
  });

  useEffect(() => {
    form.current?.querySelector('input')?.focus();
  }, []);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    create.mutate();
  }

  return (
    <Panel title="New batch">
      <form ref={form} aria-label="New batch" onSubmit={submit} className="grid gap-x-4 gap-y-5 md:grid-cols-[2fr_2fr_1fr] md:items-start">
        <Field label="Name" error={create.error?.message}>
          {(control) => (
            <TextInput
              {...control}
              required
              placeholder="Year 3 Batch 1 (AIML)"
              value={name}
              onChange={(event) => {
                setName(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Programme (optional)">
          {(control) => (
            <TextInput
              {...control}
              placeholder="CSE AIML"
              value={programme}
              onChange={(event) => {
                setProgramme(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Year of study">
          {(control) => (
            <Select
              {...control}
              options={years}
              value={year}
              onChange={(event) => {
                setYear(event.target.value);
              }}
            />
          )}
        </Field>
        <div className="flex justify-end gap-2 md:col-span-3">
          <Button onClick={onClose} disabled={create.isPending}>
            Cancel
          </Button>
          <Button type="submit" variant="primary" disabled={create.isPending}>
            {create.isPending ? 'Creating batch' : 'Create batch'}
          </Button>
        </div>
      </form>
    </Panel>
  );
}

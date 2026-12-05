import { useQuery } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { actorsQuery, auditAreas, noAuditFilters, type AuditFilters } from './api';
import { personName } from './people';

interface AuditFilterFormProps {
  applied: AuditFilters;
  onApply: (filters: AuditFilters) => void;
}

export function AuditFilterForm({ applied, onApply }: AuditFilterFormProps) {
  const actors = useQuery(actorsQuery);
  const [draft, setDraft] = useState(applied);
  const actorChoices = [
    { value: '', label: 'Everyone' },
    ...(actors.data ?? []).map((person) => ({ value: person.id, label: personName(person) })),
  ];

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    onApply(draft);
  }

  return (
    <form aria-label="Filter the audit log" onSubmit={submit} className="flex flex-col gap-3 rounded-box border border-line bg-bg p-4">
      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <Field
          label="Who"
          hint={
            actors.isError
              ? 'The list of people could not be loaded. Filter by action or date instead.'
              : 'One person, or everyone.'
          }
        >
          {(control) => (
            <Select
              {...control}
              options={actorChoices}
              value={draft.actor}
              onChange={(event) => {
                setDraft({ ...draft, actor: event.target.value });
              }}
            />
          )}
        </Field>
        <Field label="Action" hint="Text in the method or address, such as PUT /api/admin.">
          {(control) => (
            <TextInput
              {...control}
              value={draft.action}
              onChange={(event) => {
                setDraft({ ...draft, action: event.target.value });
              }}
            />
          )}
        </Field>
        <Field label="From" hint="From the start of this day.">
          {(control) => (
            <TextInput
              {...control}
              type="date"
              value={draft.from}
              onChange={(event) => {
                setDraft({ ...draft, from: event.target.value });
              }}
            />
          )}
        </Field>
        <Field label="To" hint="Up to the end of this day.">
          {(control) => (
            <TextInput
              {...control}
              type="date"
              value={draft.to}
              onChange={(event) => {
                setDraft({ ...draft, to: event.target.value });
              }}
            />
          )}
        </Field>
      </div>
      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <Field label="Area" hint="One part of the studio, or all of it.">
          {(control) => (
            <Select
              {...control}
              options={[{ value: '', label: 'All areas' }, ...auditAreas]}
              value={draft.area}
              onChange={(event) => {
                setDraft({ ...draft, area: event.target.value });
              }}
            />
          )}
        </Field>
        <label className="flex items-center gap-2 self-center text-sm text-text lg:col-span-3">
          <input
            type="checkbox"
            className="size-4 accent-action"
            checked={draft.anonymous === 'shown'}
            onChange={(event) => {
              setDraft({ ...draft, anonymous: event.target.checked ? 'shown' : '' });
            }}
          />
          Show refused calls from people who were not signed in
        </label>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button type="submit" variant="primary">
          Apply filters
        </Button>
        <Button
          onClick={() => {
            setDraft(noAuditFilters);
            onApply(noAuditFilters);
          }}
        >
          Clear filters
        </Button>
      </div>
    </form>
  );
}

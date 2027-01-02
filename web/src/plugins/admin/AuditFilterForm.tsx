import { useQuery } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { actorsQuery, auditAreas, noAuditFilters, type AuditFilters } from './api';
import { personName } from './people';

interface AuditFilterFormProps {
  applied: AuditFilters;
  filtered: boolean;
  onApply: (filters: AuditFilters) => void;
}

export function AuditFilterForm({ applied, filtered, onApply }: AuditFilterFormProps) {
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
    <form aria-label="Filter the audit log" onSubmit={submit} className="flex flex-col gap-4">
      <div className="grid grid-cols-2 items-end gap-3 lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_10rem_10rem_auto]">
        <Field label="Who">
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
        <Field label="Area">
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
        <Field label="From">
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
        <Field label="To">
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
        <div className="col-span-2 flex h-11 items-center gap-2 lg:col-span-1">
          <Button type="submit">Apply filters</Button>
          {filtered ? (
            <Button
              variant="ghost"
              onClick={() => {
                setDraft(noAuditFilters);
                onApply(noAuditFilters);
              }}
            >
              Clear
            </Button>
          ) : null}
        </div>
      </div>
      {actors.isError ? (
        <p className="text-sm text-muted">The list of people could not be loaded. Filter by area or date instead.</p>
      ) : null}
      <details open={applied.action !== '' || applied.anonymous !== ''} className="text-sm">
        <summary className="cursor-pointer font-medium text-muted hover:text-ink">
          {applied.anonymous === 'shown'
            ? 'More filters'
            : 'More filters. Refused calls from people who were not signed in are hidden.'}
        </summary>
        <div className="mt-4 flex flex-wrap items-end gap-x-8 gap-y-4">
          <div className="w-full sm:w-80">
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
          </div>
          <label className="flex min-h-11 items-center gap-2 self-start text-text sm:mt-7">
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
      </details>
    </form>
  );
}

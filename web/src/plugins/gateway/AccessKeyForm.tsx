import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { formatDate, studioDate, studioDayAfter } from '../../ui/formatDate';
import type { CreatedAccessKey, KeyLifetime } from './api';
import { useCreateAccessKey } from './useAccessKeys';

const usualDays = [30, 90, 180, 365];
const ON_A_DATE = 'date';

export interface LifetimeRules {
  defaultDays: number;
  maxDays: number;
}

interface AccessKeyFormProps {
  rules: LifetimeRules;
  onCreated: (key: CreatedAccessKey) => void;
  onCancel: () => void;
}

function choices({ defaultDays, maxDays }: LifetimeRules) {
  const days = [...new Set([...usualDays, defaultDays, maxDays])]
    .filter((count) => count <= maxDays)
    .sort((left, right) => left - right);
  return [
    ...days.map((count) => ({
      value: String(count),
      label: `${String(count)} ${count === 1 ? 'day' : 'days'}${count === defaultDays ? ' (recommended)' : ''}`,
    })),
    { value: ON_A_DATE, label: 'Until a date I choose' },
  ];
}

export function AccessKeyForm({ rules, onCreated, onCancel }: AccessKeyFormProps) {
  const [name, setName] = useState('');
  const [choice, setChoice] = useState(String(rules.defaultDays));
  const today = studioDate(new Date());
  const last = studioDayAfter(today, rules.maxDays);
  const [until, setUntil] = useState(studioDayAfter(today, rules.defaultDays));
  const creating = useCreateAccessKey(onCreated);
  const onDate = choice === ON_A_DATE;
  const dateProblem =
    !onDate || (until >= today && until <= last)
      ? undefined
      : `Choose a date from ${formatDate(today)} to ${formatDate(last)}. A key lasts at most ${String(rules.maxDays)} days.`;

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const lifetime: KeyLifetime = onDate ? { until } : { days: Number(choice) };
    creating.mutate({ name: name.trim(), lifetime });
  }

  return (
    <Panel title="Create an access key">
      <form aria-label="Create an access key" onSubmit={submit} className="flex flex-col gap-3">
        <div className="grid grid-cols-[repeat(auto-fit,minmax(220px,1fr))] gap-3">
          <Field label="Name" hint="What will you use it for? For example: My laptop, or VS Code.">
            {(control) => (
              <TextInput
                {...control}
                value={name}
                maxLength={60}
                onChange={(event) => {
                  setName(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="How long should it work?" hint="After that you create a new one.">
            {(control) => (
              <Select
                {...control}
                value={choice}
                options={choices(rules)}
                onChange={(event) => {
                  setChoice(event.target.value);
                }}
              />
            )}
          </Field>
          {onDate ? (
            <Field label="Last day it works" hint="It stops at midnight, India time, after this day." error={dateProblem}>
              {(control) => (
                <TextInput
                  {...control}
                  type="date"
                  min={today}
                  max={last}
                  value={until}
                  onChange={(event) => {
                    setUntil(event.target.value);
                  }}
                />
              )}
            </Field>
          ) : null}
        </div>
        {creating.isError ? (
          <p role="alert" className="text-sm font-medium text-err">
            {creating.error.message}
          </p>
        ) : null}
        <div className="flex flex-wrap gap-2">
          <Button
            type="submit"
            variant="primary"
            disabled={creating.isPending || name.trim() === '' || dateProblem !== undefined}
          >
            Create access key
          </Button>
          <Button onClick={onCancel}>Cancel</Button>
        </div>
      </form>
    </Panel>
  );
}

import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import type { CreatedAccessKey, KeyLifetimeDays } from './api';
import { useCreateAccessKey } from './useAccessKeys';

const lifetimes: readonly { days: KeyLifetimeDays; label: string }[] = [
  { days: 30, label: '30 days' },
  { days: 90, label: '90 days (recommended)' },
  { days: 180, label: '180 days' },
];

interface AccessKeyFormProps {
  onCreated: (key: CreatedAccessKey) => void;
  onCancel: () => void;
}

export function AccessKeyForm({ onCreated, onCancel }: AccessKeyFormProps) {
  const [name, setName] = useState('');
  const [days, setDays] = useState<KeyLifetimeDays>(90);
  const creating = useCreateAccessKey(onCreated);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    creating.mutate({ name: name.trim(), lifetimeDays: days });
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
                value={String(days)}
                options={lifetimes.map((option) => ({ value: String(option.days), label: option.label }))}
                onChange={(event) => {
                  setDays(Number(event.target.value) as KeyLifetimeDays);
                }}
              />
            )}
          </Field>
        </div>
        {creating.isError ? (
          <p role="alert" className="text-sm font-medium text-err">
            {creating.error.message}
          </p>
        ) : null}
        <div className="flex flex-wrap gap-2">
          <Button type="submit" variant="primary" disabled={creating.isPending || name.trim() === ''}>
            Create access key
          </Button>
          <Button onClick={onCancel}>Cancel</Button>
        </div>
      </form>
    </Panel>
  );
}

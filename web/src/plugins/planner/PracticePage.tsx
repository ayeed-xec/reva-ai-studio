import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Kpi, KpiRow } from '../../ui/Kpi';
import {
  kindLabels,
  practiceQuery,
  requestTime,
  stateLabels,
  toIso,
  type Reservation,
} from './api';

const kinds = [
  { value: 'practice', label: 'Practice' },
  { value: 'catch_up', label: 'Catch-up for a missed lab' },
  { value: 'personal', label: 'Personal use' },
];

export default function PracticePage() {
  const client = useQueryClient();
  const [kind, setKind] = useState<Reservation['kind']>('practice');
  const [startsAt, setStartsAt] = useState('');
  const [minutes, setMinutes] = useState('30');
  const [reason, setReason] = useState('');
  const [mine, setMine] = useState<Reservation[]>([]);
  const [error, setError] = useState<string | null>(null);
  const practice = useQuery(practiceQuery);
  const stored = practice.data?.requests ?? [];
  const known = [
    ...mine.filter((own) => !stored.some((item) => item.id === own.id)),
    ...stored,
  ];
  const shown = known;

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    setError(null);
    if (startsAt === '') {
      setError('Choose when you want the GPU.');
      return;
    }
    try {
      const made = await requestTime({
        kind,
        startsAt: toIso(startsAt),
        minutes: Number(minutes),
        reason,
      });
      setMine((list) => [made, ...list]);
      await client.invalidateQueries({ queryKey: ['planner', 'calendar'] });
      await client.invalidateQueries({ queryKey: ['planner', 'practice'] });
    } catch (failure) {
      setError(
        failure instanceof Error ? failure.message : 'The request failed.',
      );
    }
  }

  return (
    <>
      <PageHead
        title="Practice requests"
        subtitle="Ask for GPU time outside your labs. Practice is limited each week."
      />
      {practice.data === undefined ? null : (
        <KpiRow>
          <Kpi
            label="Practice this week"
            value={`${String(practice.data.usedMinutes)} of ${String(practice.data.weekMinutes)} minutes used`}
            progress={{
              value: practice.data.usedMinutes,
              max: Math.max(practice.data.weekMinutes, 1),
            }}
          />
          <Kpi
            label="Left this week"
            value={`${String(practice.data.remainingMinutes)} minutes`}
          />
        </KpiRow>
      )}
      <form
        onSubmit={(event) => void onSubmit(event)}
        className="grid max-w-xl gap-3"
      >
        <Field label="What for">
          {(control) => (
            <Select
              {...control}
              options={kinds}
              value={kind}
              onChange={(event) => {
                setKind(event.target.value as Reservation['kind']);
              }}
            />
          )}
        </Field>
        <Field label="Starts at">
          {(control) => (
            <TextInput
              {...control}
              type="datetime-local"
              value={startsAt}
              onChange={(event) => {
                setStartsAt(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Minutes">
          {(control) => (
            <TextInput
              {...control}
              type="number"
              min={1}
              value={minutes}
              onChange={(event) => {
                setMinutes(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Reason">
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
        <div>
          <Button type="submit" variant="primary">
            Request GPU time
          </Button>
        </div>
      </form>
      {error === null ? null : (
        <p role="alert" className="text-sm text-err">
          {error}
        </p>
      )}
      {shown.length === 0 ? null : (
        <Panel title="My requests">
          <ul aria-label="My requests" className="text-sm">
            {shown.map((item) => (
              <li key={item.id}>
                {kindLabels[item.kind]} on{' '}
                {new Date(item.startsAt).toLocaleString()}:{' '}
                {stateLabels[item.state]}
                {item.state === 'declined' && item.reason !== '' ? `. Reason: ${item.reason}` : ''}
              </li>
            ))}
          </ul>
        </Panel>
      )}
    </>
  );
}

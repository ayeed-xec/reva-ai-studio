import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import {
  calendarQuery,
  kindLabels,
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
  const [range] = useState(() => {
    const from = new Date();
    const to = new Date(from.getTime() + 28 * 24 * 3600 * 1000);
    return { from: from.toISOString(), to: to.toISOString() };
  });
  const calendar = useQuery(calendarQuery(range.from, range.to));
  const upcoming = (calendar.data ?? []).filter((item) =>
    mine.some((own) => own.id === item.id),
  );
  const shown = mine.map(
    (own) => upcoming.find((item) => item.id === own.id) ?? own,
  );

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
              </li>
            ))}
          </ul>
        </Panel>
      )}
    </>
  );
}

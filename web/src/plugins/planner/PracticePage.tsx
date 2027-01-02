import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Pill, type PillTone } from '../../ui/Pill';
import { Ring } from '../../ui/Ring';
import { Segmented } from '../../ui/Segmented';
import { formatDate } from '../../ui/formatDate';
import { useAudience } from '../../shell/audience';
import { useToasts } from '../../ui/toasts';
import { CancelDialog } from './CancelDialog';
import {
  hasPassed,
  kindLabels,
  practiceQuery,
  requestTime,
  stateLabels,
  toIso,
  type Reservation,
} from './api';
import { span } from './moments';

const kinds: readonly { value: Reservation['kind']; label: string; detail: string }[] = [
  { value: 'practice', label: 'Practice', detail: 'Go further with a lab' },
  { value: 'catch_up', label: 'Catch-up', detail: 'Make up a lab you missed' },
  { value: 'personal', label: 'Personal use', detail: 'Your own project' },
];

const WEEK_MS = 7 * 24 * 60 * 60 * 1000;

const lengths = [15, 30, 45, 60, 90, 120];

const tones: Record<Reservation['state'], PillTone> = {
  requested: 'info',
  confirmed: 'ok',
  declined: 'err',
  cancelled: 'neutral',
  finished: 'neutral',
};

export default function PracticePage() {
  const client = useQueryClient();
  const show = useToasts((state) => state.show);
  const audience = useAudience();
  const offered = audience === 'student' ? kinds.filter(({ value }) => value !== 'personal') : kinds;
  const [now] = useState(() => Date.now());
  const [busy, setBusy] = useState(false);
  const [cancelling, setCancelling] = useState<Reservation | null>(null);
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

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    setError(null);
    if (startsAt === '') {
      setError('Choose when you want the GPU.');
      return;
    }
    if (hasPassed(startsAt)) {
      setError('That time has passed. Choose a later start.');
      return;
    }
    setBusy(true);
    try {
      const made = await requestTime({
        kind,
        startsAt: toIso(startsAt),
        minutes: Number(minutes),
        reason,
      });
      setMine((list) => [made, ...list]);
      setStartsAt('');
      setReason('');
      show(made.state === 'confirmed' ? 'Your GPU time is booked.' : 'Your request was sent for approval.', 'ok');
      await client.invalidateQueries({ queryKey: ['planner', 'calendar'] });
      await client.invalidateQueries({ queryKey: ['planner', 'practice'] });
    } catch (failure) {
      setError(
        failure instanceof Error ? failure.message : 'The request failed.',
      );
    } finally {
      setBusy(false);
    }
  }

  const week = practice.data;
  const most = kind === 'practice' && week !== undefined ? Math.max(week.weekMinutes, 30) : 120;
  const durations = lengths.filter((length) => length <= most);

  return (
    <>
      <PageHead
        title="Practice requests"
        subtitle="Want extra time on the university GPU outside class? Ask for it here."
      />
      <div className="grid items-start gap-x-14 gap-y-10 lg:grid-cols-[minmax(0,1fr)_21rem]">
        <form aria-label="Ask for GPU time" onSubmit={(event) => void onSubmit(event)} className="flex max-w-2xl flex-col gap-7">
          <fieldset className="flex flex-col gap-2">
            <legend className="mb-2 text-sm font-medium text-ink">What is it for?</legend>
            <div className={`grid gap-3 ${offered.length === 2 ? 'sm:grid-cols-2' : 'sm:grid-cols-3'}`}>
              {offered.map((option) => (
                <label
                  key={option.value}
                  className="flex cursor-pointer flex-col gap-1 rounded-lg bg-bg p-4 shadow-cell hover:bg-side has-checked:bg-bg has-checked:shadow-cell-active has-focus-visible:outline-2 has-focus-visible:outline-action"
                >
                  <input
                    type="radio"
                    name="kind"
                    value={option.value}
                    checked={option.value === kind}
                    onChange={() => {
                      setKind(option.value);
                      setMinutes('30');
                    }}
                    className="sr-only"
                  />
                  <span className="text-base font-medium text-ink">{option.label}</span>
                  <span className="text-sm text-muted">{option.detail}</span>
                </label>
              ))}
            </div>
          </fieldset>
          <div className="grid gap-7 sm:grid-cols-2">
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
            <div className="flex flex-col items-start gap-2">
              <span aria-hidden="true" className="text-sm font-medium text-ink">How long?</span>
              <Segmented
                label="How long?"
                options={durations.map((length) => ({ value: String(length), label: `${String(length)} min` }))}
                value={minutes}
                onChange={setMinutes}
              />
            </div>
          </div>
          <Field label="Reason">
            {(control) => (
              <TextInput
                {...control}
                value={reason}
                placeholder="For example: finish the last part of the shoe lab"
                onChange={(event) => {
                  setReason(event.target.value);
                }}
              />
            )}
          </Field>
          {error === null ? null : (
            <p role="alert" className="rounded-box bg-err-bg px-4 py-3 text-sm text-err">
              {error}
            </p>
          )}
          <div>
            <Button type="submit" variant="primary" busy={busy}>
              Request GPU time
            </Button>
          </div>
        </form>
        {week === undefined ? null : (
          <section aria-label="Practice this week" className="flex items-center gap-6 rounded-panel bg-side p-7">
            <Ring part={week.remainingMinutes / Math.max(week.weekMinutes, 1)} size={84} />
            <div className="flex flex-col gap-0.5">
              <p className="text-lg font-medium tracking-tight whitespace-nowrap text-ink">{`${String(week.remainingMinutes)} minutes left`}</p>
              <p className="text-sm text-muted">{`${String(week.usedMinutes)} of ${String(week.weekMinutes)} minutes used this week`}</p>
              {week.remainingMinutes > 0 ? null : (
                <p className="text-sm text-muted">{`New minutes from ${formatDate(Date.parse(week.weekStartsAt) + WEEK_MS)}`}</p>
              )}
            </div>
          </section>
        )}
      </div>
      {known.length === 0 ? null : (
        <section className="flex max-w-2xl flex-col gap-3">
          <h2 className="text-lg font-medium tracking-tight text-ink">My requests</h2>
          <ul aria-label="My requests" className="flex flex-col divide-y divide-line/70 rounded-lg bg-bg shadow-cell">
            {known.map((item) => (
              <li key={item.id} className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 px-6 py-4">
                <div className="flex min-w-0 flex-col gap-0.5">
                  <p className="text-base font-medium text-ink">{kindLabels[item.kind]}</p>
                  <p className="text-sm text-muted">
                    {span(item.startsAt, item.endsAt)}
                    {item.state === 'declined' && item.reason !== '' ? ` · Reason: ${item.reason}` : ''}
                  </p>
                </div>
                <div className="flex items-center gap-3">
                  <Pill tone={tones[item.state]}>{stateLabels[item.state]}</Pill>
                  {(item.state === 'requested' || item.state === 'confirmed') && Date.parse(item.endsAt) > now ? (
                    <Button
                      size="sm"
                      aria-label={`Cancel ${kindLabels[item.kind]}, ${span(item.startsAt, item.endsAt)}`}
                      onClick={() => {
                        setCancelling(item);
                      }}
                    >
                      Cancel
                    </Button>
                  ) : null}
                </div>
              </li>
            ))}
          </ul>
        </section>
      )}
      {cancelling === null ? null : (
        <CancelDialog
          item={cancelling}
          detail="You can ask again for another time."
          onClose={() => {
            setCancelling(null);
          }}
        />
      )}
    </>
  );
}

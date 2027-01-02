import { useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { LabCover } from '../../ui/LabCover';
import { Pill } from '../../ui/Pill';
import { SplitLayout } from '../../ui/SplitLayout';
import { formatDate, formatDateTime } from '../../ui/formatDate';
import { Fact } from './BookingParts';
import { stateTones } from './stateTones';
import {
  PlanFields,
  PlanRowsTable,
  automaticDraft,
  overridesOf,
  type PlanDraft,
} from './PlanFields';
import {
  bookLab,
  describeAlternative,
  describeDecision,
  hasPassed,
  previewLab,
  stateLabels,
  toIso,
  toLocal,
  type Cohort,
  type Lab,
  type LabRequest,
  type PlanPreview,
  type PlannerAlternative,
  type PlannerDecision,
  type Reservation,
} from './api';
import { clockRange } from './moments';

const previewLabels: Record<Reservation['state'], string> = {
  ...stateLabels,
  requested: 'Will need approval',
  confirmed: 'Will be confirmed',
};

const decisionTones: Record<PlannerDecision['outcome'], string> = {
  approved: 'bg-ok-bg text-ok',
  needs_admin: 'bg-warn-bg text-warn',
  alternatives: 'bg-err-bg text-err',
};

interface PlanResultProps {
  preview: PlanPreview;
  busy: boolean;
  onPick: ((option: PlannerAlternative) => void) | null;
}

function PlanResult({ preview, busy, onPick }: PlanResultProps) {
  const { decision } = preview;
  return (
    <>
      <dl className="flex flex-col gap-2.5">
        <Fact label="GPU seats">{preview.seats}</Fact>
        <Fact label="Groups">{preview.groups}</Fact>
        <Fact label="Turn length">{`${String(preview.turnMinutes)} minutes`}</Fact>
        <Fact label="Working minutes a turn">{preview.workingMinutes ?? 0}</Fact>
        <Fact label="GPU minutes per student">{preview.gpuMinutesPerStudent}</Fact>
      </dl>
      <div className={`flex flex-col gap-2 rounded-box px-4 py-3 text-sm ${decisionTones[decision.outcome]}`}>
        <p className="font-medium">{describeDecision(decision)}</p>
        {decision.outcome === 'alternatives' ? (
          <ul aria-label="Alternatives" className="flex flex-col items-start gap-2">
            {(decision.options ?? []).map((option, index) => (
              <li key={index}>
                {onPick === null || option.kind === 'ask_admin' ? (
                  describeAlternative(option)
                ) : (
                  <Button
                    size="sm"
                    disabled={busy}
                    onClick={() => {
                      onPick(option);
                    }}
                  >
                    {describeAlternative(option)}
                  </Button>
                )}
              </li>
            ))}
          </ul>
        ) : null}
      </div>
      {preview.warnings.length === 0 ? null : (
        <ul aria-label="Warnings" className="list-disc pl-5 text-sm text-warn">
          {preview.warnings.map((warning) => (
            <li key={warning}>{warning}</li>
          ))}
        </ul>
      )}
    </>
  );
}

function PlanDetails({ preview, booked }: { preview: PlanPreview; booked: boolean }) {
  const rows = preview.rows ?? [];
  const labels = booked ? stateLabels : previewLabels;
  return (
    <div className="grid items-start gap-8 xl:grid-cols-2">
      {rows.length === 0 ? null : (
        <section className="flex min-w-0 flex-col gap-4">
          <h2 className="text-lg font-medium tracking-tight text-ink">Groups in the first session</h2>
          <PlanRowsTable rows={rows} caption="Groups and GPU turns in the first session" />
        </section>
      )}
      <section className="flex min-w-0 flex-col gap-4">
        <h2 className="text-lg font-medium tracking-tight text-ink">
          {preview.reservations.length === 1 ? '1 session' : `${String(preview.reservations.length)} sessions`}
        </h2>
        <ul aria-label="Sessions" className="flex flex-col divide-y divide-line/70 rounded-lg bg-bg shadow-cell">
          {preview.reservations.map((reservation) => (
            <li
              key={reservation.id}
              className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 px-5 py-3.5 text-sm"
            >
              <span className="text-ink tabular-nums">{formatDateTime(reservation.startsAt)}</span>
              <Pill tone={stateTones[reservation.state]}>{labels[reservation.state]}</Pill>
            </li>
          ))}
        </ul>
      </section>
    </div>
  );
}

export function LabBooking({ cohorts, labs }: { cohorts: readonly Cohort[]; labs: readonly Lab[] }) {
  const client = useQueryClient();
  const [picked, setCohort] = useState('');
  const cohort = picked === '' && cohorts.length === 1 ? (cohorts[0]?.id ?? '') : picked;
  const [lab, setLab] = useState('');
  const [startsAt, setStartsAt] = useState('');
  const [minutes, setMinutes] = useState('120');
  const [repeatWeeks, setRepeatWeeks] = useState('0');
  const [plan, setPlan] = useState<PlanDraft>(automaticDraft);
  const [preview, setPreview] = useState<PlanPreview | null>(null);
  const [booked, setBooked] = useState<PlanPreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const cohortOptions = [{ value: '', label: 'Choose a batch' }].concat(
    cohorts.map((item) => ({ value: item.id, label: item.name })),
  );
  const labOptions = [{ value: '', label: 'Choose a published lab' }].concat(
    labs.map((item) => ({ value: item.id, label: item.title })),
  );
  const chosenLab = labs.find((item) => item.id === lab);
  const chosenCohort = cohorts.find((item) => item.id === cohort);
  const weeks = Math.max(1, Number(repeatWeeks) || 0);
  const length = Number(minutes) || 0;
  const result = booked ?? preview;

  function change<T>(set: (value: T) => void) {
    return (value: T) => {
      set(value);
      setPreview(null);
      setBooked(null);
      setError(null);
    };
  }

  function request(): LabRequest | null {
    if (cohort === '' || chosenLab === undefined || startsAt === '') {
      setError('Choose a batch, a published lab and a start time.');
      return null;
    }
    if (hasPassed(startsAt)) {
      setError('That time has passed. Choose a later start.');
      return null;
    }
    return {
      cohortId: cohort,
      assignmentId: null,
      labId: chosenLab.id,
      labVersion: chosenLab.latest_version,
      startsAt: toIso(startsAt),
      minutes: Number(minutes),
      repeatWeeks: Number(repeatWeeks),
      plan: overridesOf(plan),
    };
  }

  async function send(
    work: (body: LabRequest) => Promise<void>,
    fallback: string,
    change: Partial<LabRequest> = {},
  ) {
    setError(null);
    const wanted = request();
    const body = wanted === null ? null : { ...wanted, ...change };
    if (body === null) {
      return;
    }
    setBusy(true);
    try {
      await work(body);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : fallback);
    } finally {
      setBusy(false);
    }
  }

  async function onPreview(event: FormEvent) {
    event.preventDefault();
    setBooked(null);
    await send(async (body) => {
      setPreview(await previewLab(body));
    }, 'The preview failed.');
  }

  async function onConfirm() {
    await send(async (body) => {
      setBooked(await bookLab(body));
      setPreview(null);
      await client.invalidateQueries({ queryKey: ['planner'] });
    }, 'The booking failed.');
  }

  async function onPick(option: PlannerAlternative) {
    const change: Partial<LabRequest> = {};
    if (option.starts_at !== undefined) {
      change.startsAt = option.starts_at;
      setStartsAt(toLocal(option.starts_at));
    }
    if (option.minutes !== undefined) {
      change.minutes = option.minutes;
      setMinutes(String(option.minutes));
    }
    if (option.students_per_share !== undefined) {
      const draft = { ...plan, studentsPerShare: String(option.students_per_share) };
      change.plan = overridesOf(draft);
      setPlan(draft);
    }
    await send(async (body) => {
      setPreview(await previewLab(body));
    }, 'The preview failed.', change);
  }

  const direct = result === null || result.decision.outcome === 'approved';

  const summary = (
    <>
      {chosenLab === undefined ? null : (
        <div className="aspect-[16/9] overflow-hidden rounded-box">
          <LabCover key={chosenLab.id} lab={chosenLab.id} title={chosenLab.title} />
        </div>
      )}
      <div className="flex flex-col gap-1">
        <h2 className="text-md font-medium tracking-tight text-ink">
          {booked !== null
            ? direct
              ? 'Booked'
              : 'Sent for approval'
            : preview === null
              ? 'Your booking'
              : direct
                ? 'Ready to book'
                : 'Needs approval'}
        </h2>
        <p className="text-sm text-muted">{chosenLab?.title ?? 'No lab chosen'}</p>
      </div>
      <dl className="flex flex-col gap-2.5">
        <Fact label="Batch">{chosenCohort?.name ?? 'Not chosen'}</Fact>
        {chosenCohort === undefined ? null : <Fact label="Students">{chosenCohort.enrolled}</Fact>}
        <Fact label={weeks === 1 ? 'Date' : 'First date'}>
          {startsAt === '' ? 'Not chosen' : formatDate(toIso(startsAt))}
        </Fact>
        {startsAt === '' ? null : (
          <Fact label="Time">
            {clockRange(toIso(startsAt), Date.parse(toIso(startsAt)) + length * 60_000)}
          </Fact>
        )}
        <Fact label="Sessions">{weeks === 1 ? '1' : `${String(weeks)}, every week`}</Fact>
      </dl>
      {result === null ? null : (
        <PlanResult
          preview={result}
          busy={busy}
          onPick={booked === null ? (option) => void onPick(option) : null}
        />
      )}
      {error === null ? null : (
        <p role="alert" className="text-sm text-err">
          {error}
        </p>
      )}
      <div className="flex flex-wrap gap-2 pt-2">
        {preview === null ? null : (
          <Button variant="primary" disabled={busy} onClick={() => void onConfirm()}>
            {direct ? 'Confirm booking' : 'Send for approval'}
          </Button>
        )}
        <Button type="submit" variant={result === null ? 'primary' : 'secondary'} disabled={busy}>
          Preview
        </Button>
      </div>
    </>
  );

  return (
    <>
      <form aria-label="Book a lab" onSubmit={(event) => void onPreview(event)}>
        <SplitLayout aside={summary}>
          <div className="grid gap-x-6 gap-y-7 sm:grid-cols-2">
            <Field label="Batch">
              {(control) => (
                <Select
                  {...control}
                  options={cohortOptions}
                  value={cohort}
                  onChange={(event) => {
                    change(setCohort)(event.target.value);
                  }}
                />
              )}
            </Field>
            <Field label="Lab">
              {(control) => (
                <Select
                  {...control}
                  options={labOptions}
                  value={lab}
                  onChange={(event) => {
                    change(setLab)(event.target.value);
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
                    change(setStartsAt)(event.target.value);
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
                    change(setMinutes)(event.target.value);
                  }}
                />
              )}
            </Field>
            <Field label="Repeat weeks" hint="0 books one date. 12 books this lab at the same time for 12 weeks.">
              {(control) => (
                <TextInput
                  {...control}
                  type="number"
                  min={0}
                  max={26}
                  value={repeatWeeks}
                  onChange={(event) => {
                    change(setRepeatWeeks)(event.target.value);
                  }}
                />
              )}
            </Field>
          </div>
          <details className="text-sm">
            <summary className="cursor-pointer font-medium text-ink">Group plan (optional)</summary>
            <p className="mt-2 mb-5 max-w-[60ch] text-muted">
              Empty fields keep the automatic plan. Putting more students on a share than the measured memory allows
              needs an administrator.
            </p>
            <PlanFields draft={plan} onChange={change(setPlan)} />
          </details>
        </SplitLayout>
      </form>
      {result === null ? null : <PlanDetails preview={result} booked={booked !== null} />}
    </>
  );
}

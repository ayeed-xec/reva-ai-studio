import { useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { Icon } from '../../ui/Icon';
import { Pill } from '../../ui/Pill';
import { SplitLayout } from '../../ui/SplitLayout';
import { formatDate, formatDateTime } from '../../ui/formatDate';
import { useToasts } from '../../ui/toasts';
import { Fact } from './BookingParts';
import { automaticDraft, overridesOf } from './PlanFields';
import { bookLab, hasPassed, previewLab, toIso, type Cohort, type Lab, type LabRequest, type PlanPreview } from './api';
import { clockRange } from './moments';

const WEEK_MS = 7 * 24 * 60 * 60 * 1000;
const MOST_WEEKS = 26;
const NO_LAB = 'none';

interface Week {
  key: number;
  lab: string;
  checked?: PlanPreview;
  booked?: PlanPreview;
}

function Outcome({ week }: { week: Week }) {
  if (week.lab === NO_LAB) {
    return <span className="text-sm text-muted">No class</span>;
  }
  if (week.booked !== undefined) {
    return week.booked.decision.outcome === 'approved' ? (
      <Pill tone="ok">Booked</Pill>
    ) : (
      <Pill tone="warn">Waiting for approval</Pill>
    );
  }
  if (week.checked === undefined) {
    return null;
  }
  return week.checked.decision.outcome === 'approved' ? (
    <Pill tone="ok">Fits</Pill>
  ) : (
    <Pill tone="warn">{week.checked.decision.outcome === 'alternatives' ? 'Does not fit' : 'Needs approval'}</Pill>
  );
}

export function TermBooking({ cohorts, labs }: { cohorts: readonly Cohort[]; labs: readonly Lab[] }) {
  const client = useQueryClient();
  const show = useToasts((state) => state.show);
  const [picked, setPicked] = useState('');
  const [startsAt, setStartsAt] = useState('');
  const [minutes, setMinutes] = useState('120');
  const [weeks, setWeeks] = useState<readonly Week[]>([]);
  const [nextKey, setNextKey] = useState(1);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const cohort = picked === '' && cohorts.length === 1 ? (cohorts[0]?.id ?? '') : picked;
  const chosen = cohorts.find((item) => item.id === cohort);
  const titles = new Map<string, string>(labs.map((lab) => [lab.id, lab.title]));
  const length = Number(minutes) || 0;
  const withLab = weeks.filter((week) => week.lab !== NO_LAB);
  const toBook = withLab.filter((week) => week.booked === undefined);
  const started = weeks.some((week) => week.booked !== undefined);
  const checked = toBook.length > 0 && toBook.every((week) => week.checked !== undefined);
  const needApproval = toBook.filter(
    (week) => week.checked !== undefined && week.checked.decision.outcome !== 'approved',
  ).length;

  function startOf(place: number) {
    return new Date(Date.parse(toIso(startsAt)) + place * WEEK_MS).toISOString();
  }

  function rearrange(change: (list: readonly Week[]) => readonly Week[]) {
    setWeeks((list) => change(list).map(({ key, lab }) => ({ key, lab })));
    setError(null);
  }

  function add(lab: string) {
    rearrange((list) => [...list, { key: nextKey, lab }]);
    setNextKey(nextKey + 1);
  }

  function moveUp(place: number) {
    rearrange((list) => {
      const before = list[place - 1];
      const moved = list[place];
      return before === undefined || moved === undefined
        ? list
        : [...list.slice(0, place - 1), moved, before, ...list.slice(place + 1)];
    });
  }

  function requestFor(week: Week, place: number): LabRequest | null {
    const lab = labs.find((item) => item.id === week.lab);
    return lab === undefined
      ? null
      : {
          cohortId: cohort,
          assignmentId: null,
          labId: lab.id,
          labVersion: lab.latest_version,
          startsAt: startOf(place),
          minutes: length,
          repeatWeeks: 0,
          plan: overridesOf(automaticDraft),
        };
  }

  async function eachWeek(work: (request: LabRequest) => Promise<PlanPreview>, kept: 'checked' | 'booked') {
    for (const [place, week] of weeks.entries()) {
      const request = week.booked === undefined ? requestFor(week, place) : null;
      if (request !== null) {
        const answer = await work(request);
        setWeeks((list) => list.map((item) => (item.key === week.key ? { ...item, [kept]: answer } : item)));
      }
    }
  }

  async function run(work: () => Promise<void>, fallback: string) {
    if (cohort === '' || startsAt === '' || withLab.length === 0) {
      setError('Choose a batch, the first class and at least one lab.');
      return;
    }
    if (length < 1) {
      setError('Enter how many minutes each class lasts.');
      return;
    }
    if (!started && hasPassed(startsAt)) {
      setError('That time has passed. Choose a later first class.');
      return;
    }
    setError(null);
    setBusy(true);
    try {
      await work();
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : fallback);
    } finally {
      setBusy(false);
    }
  }

  async function onCheck(event: FormEvent) {
    event.preventDefault();
    await run(() => eachWeek(previewLab, 'checked'), 'The timetable could not be checked.');
  }

  async function onBook() {
    await run(async () => {
      try {
        await eachWeek(bookLab, 'booked');
        show('The semester timetable is saved.', 'ok');
      } finally {
        await client.invalidateQueries({ queryKey: ['planner'] });
      }
    }, 'The booking stopped.');
  }

  const locked = busy || started;
  const finished = started && toBook.length === 0;
  const summary = (
    <>
      <div className="flex flex-col gap-1">
        <h2 className="text-md font-medium tracking-tight text-ink">{finished ? 'Semester booked' : 'Your semester'}</h2>
        <p className="text-sm text-muted">{chosen?.name ?? 'No batch chosen'}</p>
      </div>
      <dl className="flex flex-col gap-2.5">
        <Fact label="Labs">{withLab.length}</Fact>
        <Fact label="Class time">{`${String(Math.round((withLab.length * length) / 6) / 10)} hours`}</Fact>
        {startsAt === '' || weeks.length === 0 ? null : (
          <>
            <Fact label="First week">{formatDate(startOf(0))}</Fact>
            <Fact label="Last week">{formatDate(startOf(weeks.length - 1))}</Fact>
            <Fact label="Time">{clockRange(startOf(0), new Date(Date.parse(startOf(0)) + length * 60_000).toISOString())}</Fact>
          </>
        )}
      </dl>
      {needApproval === 0 || !checked ? null : (
        <p className="rounded-box bg-warn-bg px-4 py-3 text-sm text-warn">
          {`${needApproval === 1 ? '1 week goes' : `${String(needApproval)} weeks go`} to an administrator for approval. To avoid that, choose another day or time.`}
        </p>
      )}
      {error === null ? null : (
        <p role="alert" className="text-sm text-err">
          {started && !finished ? `${error} Weeks marked Booked are saved. Book again for the rest.` : error}
        </p>
      )}
      <div className="flex flex-wrap gap-2 pt-2">
        {finished ? (
          <Button
            onClick={() => {
              setWeeks([]);
              setStartsAt('');
            }}
          >
            Plan another semester
          </Button>
        ) : checked ? (
          <Button key="book" variant="primary" busy={busy} onClick={() => void onBook()}>
            {toBook.length === 1 ? 'Book 1 lab' : `Book ${String(toBook.length)} labs`}
          </Button>
        ) : (
          <Button key="check" type="submit" variant="primary" busy={busy}>
            Check the weeks
          </Button>
        )}
      </div>
    </>
  );

  return (
    <form aria-label="Book a semester" noValidate onSubmit={(event) => void onCheck(event)}>
      <SplitLayout aside={summary}>
        <div className="grid gap-x-6 gap-y-7 sm:grid-cols-3">
          <Field label="Batch">
            {(control) => (
              <Select
                {...control}
                disabled={locked}
                value={cohort}
                options={[{ value: '', label: 'Choose a batch' }, ...cohorts.map(({ id, name }) => ({ value: id, label: name }))]}
                onChange={(event) => {
                  setPicked(event.target.value);
                  rearrange((list) => list);
                }}
              />
            )}
          </Field>
          <Field label="First class">
            {(control) => (
              <TextInput
                {...control}
                type="datetime-local"
                disabled={locked}
                value={startsAt}
                onChange={(event) => {
                  setStartsAt(event.target.value);
                  rearrange((list) => list);
                }}
              />
            )}
          </Field>
          <Field label="Minutes each week">
            {(control) => (
              <TextInput
                {...control}
                type="number"
                min={1}
                max={720}
                disabled={locked}
                value={minutes}
                onChange={(event) => {
                  setMinutes(event.target.value);
                  rearrange((list) => list);
                }}
              />
            )}
          </Field>
        </div>
        {weeks.length === 0 ? null : (
          <ol aria-label="Weeks" className="flex flex-col divide-y divide-line rounded-lg bg-bg shadow-cell">
            {weeks.map((week, place) => {
              const name = week.lab === NO_LAB ? 'No lab' : (titles.get(week.lab) ?? 'Lab');
              const number = `Week ${String(place + 1)}`;
              return (
                <li key={week.key} className="flex flex-wrap items-center gap-x-4 gap-y-2 px-5 py-3">
                  <div className="flex min-w-0 flex-1 basis-full flex-col gap-0.5 sm:basis-0">
                    <span className={`text-base font-medium ${week.lab === NO_LAB ? 'text-muted' : 'text-ink'}`}>{name}</span>
                    <span className="text-sm text-muted tabular-nums">
                      {startsAt === '' ? number : `${number}, ${formatDateTime(startOf(place))}`}
                    </span>
                  </div>
                  <Outcome week={week} />
                  {locked ? null : (
                    <div className="flex gap-1">
                      <Button
                        size="sm"
                        variant="ghost"
                        disabled={place === 0}
                        aria-label={`Move ${number} earlier`}
                        onClick={() => {
                          moveUp(place);
                        }}
                      >
                        Earlier
                      </Button>
                      <Button
                        size="sm"
                        variant="ghost"
                        aria-label={`Remove ${number}`}
                        title="Remove"
                        onClick={() => {
                          rearrange((list) => list.filter((item) => item.key !== week.key));
                        }}
                      >
                        <Icon name="close" size={14} />
                      </Button>
                    </div>
                  )}
                </li>
              );
            })}
          </ol>
        )}
        {locked || weeks.length >= MOST_WEEKS ? null : (
          <Field
            label={weeks.length === 0 ? 'Lab for week 1' : `Add week ${String(weeks.length + 1)}`}
            hint="Each choice takes the next week. Choose No lab for a holiday or exam week."
          >
            {(control) => (
              <Select
                {...control}
                value=""
                options={[
                  { value: '', label: 'Choose a published lab' },
                  { value: NO_LAB, label: 'No lab this week' },
                  ...labs
                    .filter((lab) => !weeks.some((week) => week.lab === lab.id))
                    .map((lab) => ({ value: lab.id, label: lab.title })),
                ]}
                onChange={(event) => {
                  if (event.target.value !== '') {
                    add(event.target.value);
                  }
                }}
              />
            )}
          </Field>
        )}
      </SplitLayout>
    </form>
  );
}

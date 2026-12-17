import { useQuery } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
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
  previewLab,
  publishedLabsQuery,
  stateLabels,
  teachingCohortsQuery,
  toIso,
  type LabRequest,
  type PlanPreview,
} from './api';

function PreviewPanel({
  preview,
  title,
}: {
  preview: PlanPreview;
  title: string;
}) {
  const { decision } = preview;
  return (
    <Panel title={title}>
      <dl className="grid grid-cols-2 gap-2 text-sm">
        <dt>GPU seats</dt>
        <dd>{preview.seats}</dd>
        <dt>Groups</dt>
        <dd>{preview.groups}</dd>
        <dt>Turn length</dt>
        <dd>{preview.turnMinutes} minutes</dd>
        <dt>GPU minutes per student</dt>
        <dd>{preview.gpuMinutesPerStudent}</dd>
        <dt>Working minutes a turn</dt>
        <dd>{preview.workingMinutes ?? 0}</dd>
        <dt>Sessions</dt>
        <dd>{preview.reservations.length}</dd>
      </dl>
      {(preview.rows ?? []).length === 0 ? null : (
        <PlanRowsTable
          rows={preview.rows ?? []}
          caption="Groups and GPU turns in the first session"
        />
      )}
      <p className="mt-2 text-sm font-semibold">{describeDecision(decision)}</p>
      {decision.outcome === 'alternatives' ? (
        <ul aria-label="Alternatives" className="list-disc pl-5 text-sm">
          {(decision.options ?? []).map((option, index) => (
            <li key={index}>{describeAlternative(option)}</li>
          ))}
        </ul>
      ) : null}
      {preview.warnings.length === 0 ? null : (
        <ul aria-label="Warnings" className="list-disc pl-5 text-sm text-warn">
          {preview.warnings.map((warning) => (
            <li key={warning}>{warning}</li>
          ))}
        </ul>
      )}
      <ul aria-label="Sessions" className="mt-2 text-sm">
        {preview.reservations.map((reservation) => (
          <li key={reservation.id}>
            {new Date(reservation.startsAt).toLocaleString()} —{' '}
            {stateLabels[reservation.state]}
          </li>
        ))}
      </ul>
    </Panel>
  );
}

export default function BookingPage() {
  const cohorts = useQuery(teachingCohortsQuery);
  const labs = useQuery(publishedLabsQuery);
  const [cohort, setCohort] = useState('');
  const [lab, setLab] = useState('');
  const [startsAt, setStartsAt] = useState('');
  const [minutes, setMinutes] = useState('180');
  const [repeatWeeks, setRepeatWeeks] = useState('0');
  const [plan, setPlan] = useState<PlanDraft>(automaticDraft);
  const [preview, setPreview] = useState<PlanPreview | null>(null);
  const [booked, setBooked] = useState<PlanPreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const cohortOptions = [{ value: '', label: 'Choose a batch' }].concat(
    (cohorts.data ?? []).map((item) => ({ value: item.id, label: item.name })),
  );
  const labOptions = [{ value: '', label: 'Choose a published lab' }].concat(
    (labs.data ?? []).map((item) => ({ value: item.id, label: item.title })),
  );
  const chosenLab = labs.data?.find((item) => item.id === lab);

  function request(): LabRequest | null {
    if (cohort === '' || chosenLab === undefined || startsAt === '') {
      setError('Choose a batch, a published lab and a start time.');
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

  async function onPreview(event: FormEvent) {
    event.preventDefault();
    setError(null);
    setBooked(null);
    const body = request();
    if (body === null) {
      return;
    }
    try {
      setPreview(await previewLab(body));
    } catch (failure) {
      setError(
        failure instanceof Error ? failure.message : 'The preview failed.',
      );
    }
  }

  async function onConfirm() {
    const body = request();
    if (body === null) {
      return;
    }
    try {
      setBooked(await bookLab(body));
      setPreview(null);
    } catch (failure) {
      setError(
        failure instanceof Error ? failure.message : 'The booking failed.',
      );
    }
  }

  return (
    <>
      <PageHead
        title="Timetable and booking"
        subtitle="Book one lab or a semester timetable. Preview the groups, GPU turns and minutes per student before you confirm."
      />
      <form
        onSubmit={(event) => void onPreview(event)}
        className="grid max-w-xl gap-3"
      >
        <Field label="Batch">
          {(control) => (
            <Select
              {...control}
              options={cohortOptions}
              value={cohort}
              onChange={(event) => {
                setCohort(event.target.value);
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
                setLab(event.target.value);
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
        <Field
          label="Repeat weeks"
          hint="0 books one date; a number books the same time every week."
        >
          {(control) => (
            <TextInput
              {...control}
              type="number"
              min={0}
              max={26}
              value={repeatWeeks}
              onChange={(event) => {
                setRepeatWeeks(event.target.value);
              }}
            />
          )}
        </Field>
        <details className="text-sm">
          <summary className="cursor-pointer font-semibold text-ink">
            Group plan (optional)
          </summary>
          <p className="my-2 text-muted">
            Leave fields empty for the automatic plan. Putting more students on
            a share than the measured memory allows needs an administrator.
          </p>
          <PlanFields draft={plan} onChange={setPlan} />
        </details>
        <div className="flex gap-2">
          <Button type="submit" variant="primary">
            Preview
          </Button>
          {preview === null ? null : (
            <Button onClick={() => void onConfirm()}>Confirm booking</Button>
          )}
        </div>
      </form>
      {error === null ? null : (
        <p role="alert" className="text-sm text-err">
          {error}
        </p>
      )}
      {preview === null ? null : (
        <PreviewPanel preview={preview} title="Preview" />
      )}
      {booked === null ? null : (
        <PreviewPanel preview={booked} title="Booked" />
      )}
    </>
  );
}

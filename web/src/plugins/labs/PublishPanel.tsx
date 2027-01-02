import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import {
  capacityQuery,
  classSlotsQuery,
  publish,
  type BatchChoice,
  type ClassSlot,
  type LabCapacity,
  type LabDetail,
  type LabVersion,
  type Rung,
} from './api';
import { experimentsQuery, timetablePath } from './experimentsApi';
import { describeSlot, formatMoment, formatPeriod, readyReasons } from './labels';
import { requiredFiles } from './labSteps';
import { useBatchChoices, useManagesBatches } from './useLabRights';
import { fromStudioInput, toStudioInput } from '../../ui/formatDate';

const week = 7 * 24 * 60 * 60 * 1000;

interface NoticeProps {
  rung: Rung;
  slot: ClassSlot | undefined;
  answer: LabCapacity | undefined;
}

function CapacityNotice({ rung, slot, answer }: NoticeProps) {
  if (rung !== 'training_slice') {
    return (
      <p role="status" className="flex items-start gap-2 text-sm text-text">
        <Pill tone="ok">Ready</Pill>
        {readyReasons[rung]}
      </p>
    );
  }
  if (slot === undefined) {
    return (
      <p role="status" className="flex items-start gap-2 text-sm text-text">
        <Pill tone="warn">Class session needed</Pill>
        Pick a class session so the studio can reserve the training GPU for it.
      </p>
    );
  }
  if (answer === undefined) {
    return (
      <p role="status" className="text-sm text-muted">
        Checking the shared training GPU for {slot.name}
      </p>
    );
  }
  if (answer.state === 'conflict' && answer.conflict !== null) {
    return (
      <p role="status" className="flex items-start gap-2 text-sm text-text">
        <Pill tone="err">Conflict</Pill>
        The shared training GPU is reserved for {answer.conflict.class_name} ({answer.conflict.lab_title}),{' '}
        {formatPeriod(answer.conflict.starts_at, answer.conflict.ends_at)}. Pick another class session, or change this
        lab to use the class model.
      </p>
    );
  }
  return (
    <p role="status" className="flex items-start gap-2 text-sm text-text">
      <Pill tone="info">Reserved</Pill>
      The shared training GPU will be held for {describeSlot(slot)}. Keep the models small: the whole class shares one
      GPU.
    </p>
  );
}

interface PublishFormProps {
  lab: LabDetail;
  version: LabVersion;
  batches: readonly BatchChoice[];
}

function PublishForm({ lab, version, batches }: PublishFormProps) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const slots = useQuery(classSlotsQuery);
  const [slotId, setSlotId] = useState('');
  const [chosen, setChosen] = useState('');
  const [opensAt, setOpensAt] = useState(() => toStudioInput(new Date()));
  const [dueAt, setDueAt] = useState(() => toStudioInput(new Date(Date.now() + week)));
  const [published, setPublished] = useState<string | null>(null);
  const [untested, setUntested] = useState(false);
  const experiments = useQuery(experimentsQuery(lab.id, version.number));
  const needsTrial =
    version.published_at === null &&
    (experiments.data?.experiments.length ?? 0) > 0 &&
    experiments.data?.readiness.trial_passed === false;
  const batchId = chosen !== '' ? chosen : batches.length === 1 ? (batches[0]?.id ?? '') : '';
  const batch = batches.find((candidate) => candidate.id === batchId);
  const slot = slots.data?.find((candidate) => candidate.id === slotId);
  const rung = version.manifest.rung;
  const needsCheck = rung === 'training_slice' && slot !== undefined;
  const capacity = useQuery(capacityQuery(lab.id, version.number, slot?.id ?? null, needsCheck));
  const missing = requiredFiles.filter((name) => !version.files.includes(name));
  const early = opensAt !== '' && dueAt !== '' && dueAt <= opensAt;
  const blocked =
    missing.length > 0 ||
    early ||
    batch === undefined ||
    (rung === 'training_slice' && (slot === undefined || capacity.data?.state !== 'reserved')) ||
    (needsTrial && !untested);
  const release = useMutation({
    mutationFn: () =>
      publish(lab.id, version.number, {
        cohort_id: batchId,
        class_slot_id: slot?.id ?? null,
        opens_at: fromStudioInput(opensAt),
        due_at: fromStudioInput(dueAt),
        acknowledged_untested: needsTrial && untested,
      }),
    onSuccess: async ({ capacity: held }) => {
      const reserved = held === 'reserved' && slot !== undefined ? ` The shared training GPU is held for ${slot.name}.` : '';
      const text = `Published ${lab.slug} to ${batch?.name ?? 'your batch'}. Students see it from ${formatMoment(fromStudioInput(opensAt))}.${reserved}`;
      setPublished(text);
      show(text, 'ok');
      await queryClient.invalidateQueries({ queryKey: ['labs'] });
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    release.mutate();
  }

  const slotOptions = [
    { value: '', label: 'No class session (students work on their own)' },
    ...(slots.data ?? [])
      .filter((candidate) => candidate.cohort_id === batchId)
      .map((candidate) => ({ value: candidate.id, label: describeSlot(candidate) })),
  ];

  return (
    <form aria-label="Publish" onSubmit={submit} className="flex flex-col gap-5">
      <p className="max-w-[64ch] text-sm text-muted">
        Students see the lab from the opening time. Work handed in after the due time is marked late. Publishing locks the
        files; later changes need a new version.
      </p>
      <div className="grid gap-4 sm:grid-cols-3">
        <Field label="Batch">
          {(control) => (
            <Select
              {...control}
              required
              value={batchId}
              onChange={(event) => {
                setChosen(event.target.value);
                setSlotId('');
              }}
              options={[{ value: '', label: 'Choose a batch' }, ...batches.map((item) => ({ value: item.id, label: item.name }))]}
            />
          )}
        </Field>
        <Field label="Opens">
          {(control) => (
            <TextInput
              {...control}
              type="datetime-local"
              required
              value={opensAt}
              onChange={(event) => {
                setOpensAt(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Due" error={early ? 'Choose a time after the lab opens.' : undefined}>
          {(control) => (
            <TextInput
              {...control}
              type="datetime-local"
              required
              value={dueAt}
              onChange={(event) => {
                setDueAt(event.target.value);
              }}
            />
          )}
        </Field>
      </div>
      <details open={rung === 'training_slice'}>
        <summary className="cursor-pointer text-sm font-medium text-ink">Class session (optional)</summary>
        <div className="mt-3 max-w-md">
          <Field
            label="Class session"
            hint="Choose one if students will run this lab together in class."
            error={slots.isError ? 'Class sessions could not be loaded.' : undefined}
          >
            {(control) => (
              <Select
                {...control}
                options={slotOptions}
                value={slotId}
                onChange={(event) => {
                  setSlotId(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
      </details>
      <CapacityNotice rung={rung} slot={slot} answer={capacity.data} />
      {missing.length === 0 ? null : (
        <p className="text-sm text-warn">
          Add {missing.join(' and ')} to the lab files before publishing.{' '}
          <Link to="?step=content" replace className="font-medium text-action">
            Go to Content
          </Link>
        </p>
      )}
      {capacity.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {capacity.error.message}
        </p>
      )}
      {needsTrial ? (
        <div className="flex flex-col gap-1 text-sm">
          <p className="text-warn">
            Run a trial of this version and let every check pass before publishing.{' '}
            <Link to="?step=test" replace className="font-medium text-action">
              Go to Test
            </Link>
          </p>
          <label className="flex items-center gap-2">
            <input
              type="checkbox"
              checked={untested}
              onChange={(event) => {
                setUntested(event.target.checked);
              }}
            />
            Publish without a passing trial run
          </label>
        </div>
      ) : null}
      {release.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {release.error.message}
        </p>
      )}
      {published === null ? null : (
        <p role="status" className="flex flex-wrap items-center gap-2 text-sm text-text">
          {published}
          <ButtonLink to="/grading/review">See submissions</ButtonLink>
          <ButtonLink to={timetablePath}>Timetable and booking</ButtonLink>
        </p>
      )}
      <div className="flex justify-end">
        <Button type="submit" variant="primary" disabled={blocked || release.isPending}>
          {release.isPending ? 'Publishing' : batch === undefined ? 'Publish to a batch' : `Publish to ${batch.name}`}
        </Button>
      </div>
    </form>
  );
}

export function PublishPanel({ lab, version }: { lab: LabDetail; version: LabVersion }) {
  const batches = useBatchChoices();
  const managesBatches = useManagesBatches();
  return (
    <Panel title="Publish to a batch">
      <QueryStatus query={batches} loading="Loading your batches" failure="Your batches could not be loaded">
        {(list) =>
          list.length === 0 && managesBatches ? (
            <EmptyState
              title="No batches exist yet"
              detail="Create a batch and add its students, then come back here to publish this lab."
              action={<ButtonLink to="/batches">Go to Batches</ButtonLink>}
            />
          ) : list.length === 0 ? (
            <EmptyState
              title="You do not teach any batch yet"
              detail="The AI Lab administrators add you to the batches you teach. Once they have, come back here to publish this lab."
              action={<ButtonLink to="/batches">Go to My batches</ButtonLink>}
            />
          ) : (
            <PublishForm lab={lab} version={version} batches={list} />
          )
        }
      </QueryStatus>
    </Panel>
  );
}

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { useToasts } from '../../ui/toasts';
import {
  capacityQuery,
  classSlotsQuery,
  publish,
  type ClassSlot,
  type LabCapacity,
  type LabDetail,
  type LabVersion,
  type Rung,
} from './api';
import { describeSlot, formatPeriod, fromLocalInput, readyReasons, toLocalInput } from './labels';

const requiredFiles = ['notebook.ipynb', 'checks.py'];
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
        <Pill tone="warn">Class slot needed</Pill>
        A training lab reserves the shared GPU slice for its class&apos;s time. Choose a class slot.
      </p>
    );
  }
  if (answer === undefined) {
    return (
      <p role="status" className="text-sm text-muted">
        Checking the shared GPU slice for {slot.name}
      </p>
    );
  }
  if (answer.state === 'conflict' && answer.conflict !== null) {
    return (
      <p role="status" className="flex items-start gap-2 text-sm text-text">
        <Pill tone="err">Conflict</Pill>
        The shared training slice is reserved for {answer.conflict.class_name} ({answer.conflict.lab_title}),{' '}
        {formatPeriod(answer.conflict.starts_at, answer.conflict.ends_at)}. Choose another class slot, or change this
        lab to a shared model.
      </p>
    );
  }
  return (
    <p role="status" className="flex items-start gap-2 text-sm text-text">
      <Pill tone="info">Reserved</Pill>
      The shared training slice will be held for {describeSlot(slot)}. Keep the models small: the class shares one
      slice.
    </p>
  );
}

export function PublishPanel({ lab, version }: { lab: LabDetail; version: LabVersion }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const slots = useQuery(classSlotsQuery);
  const [slotId, setSlotId] = useState('');
  const [cohort, setCohort] = useState('');
  const [opensAt, setOpensAt] = useState(() => toLocalInput(new Date()));
  const [dueAt, setDueAt] = useState(() => toLocalInput(new Date(Date.now() + week)));
  const slot = slots.data?.find((candidate) => candidate.id === slotId);
  const rung = version.manifest.rung;
  const needsCheck = rung === 'training_slice' && slot !== undefined;
  const capacity = useQuery(capacityQuery(lab.id, version.number, slot?.id ?? null, needsCheck));
  const missing = requiredFiles.filter((name) => !version.files.includes(name));
  const blocked =
    missing.length > 0 ||
    cohort.trim() === '' ||
    (rung === 'training_slice' && (slot === undefined || capacity.data?.state !== 'reserved'));
  const release = useMutation({
    mutationFn: () =>
      publish(lab.id, version.number, {
        cohort_id: cohort.trim(),
        class_slot_id: slot?.id ?? null,
        opens_at: fromLocalInput(opensAt),
        due_at: fromLocalInput(dueAt),
      }),
    onSuccess: async ({ capacity: held }) => {
      const reserved = held === 'reserved' && slot !== undefined ? ` The shared training slice is held for ${slot.name}.` : '';
      show(`Published ${lab.slug} version ${String(version.number)}.${reserved}`, 'ok');
      await queryClient.invalidateQueries({ queryKey: ['labs'] });
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    release.mutate();
  }

  const slotOptions = [
    { value: '', label: 'No class slot (self-paced)' },
    ...(slots.data ?? []).map((candidate) => ({ value: candidate.id, label: describeSlot(candidate) })),
  ];

  return (
    <Panel title={`Publish version ${String(version.number)}`}>
      <form aria-label="Publish" onSubmit={submit} className="flex flex-col gap-3">
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label="Class slot" error={slots.isError ? 'Class slots could not be loaded.' : undefined}>
            {(control) => (
              <Select
                {...control}
                options={slotOptions}
                value={slotId}
                onChange={(event) => {
                  const chosen = slots.data?.find((candidate) => candidate.id === event.target.value);
                  setSlotId(event.target.value);
                  if (chosen !== undefined) {
                    setCohort(chosen.cohort_id);
                  }
                }}
              />
            )}
          </Field>
          <Field label="Cohort id" hint="Filled in from the class slot; enter it for a self-paced lab.">
            {(control) => (
              <TextInput
                {...control}
                required
                readOnly={slot !== undefined}
                value={cohort}
                onChange={(event) => {
                  setCohort(event.target.value);
                }}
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
          <Field label="Due">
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
        <CapacityNotice rung={rung} slot={slot} answer={capacity.data} />
        {missing.length === 0 ? null : (
          <p className="text-sm text-warn">Upload {missing.join(' and ')} before publishing.</p>
        )}
        {capacity.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {capacity.error.message}
          </p>
        )}
        {release.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {release.error.message}
          </p>
        )}
        <div>
          <Button type="submit" variant="primary" disabled={blocked || release.isPending}>
            {release.isPending ? 'Publishing' : `Publish version ${String(version.number)}`}
          </Button>
        </div>
      </form>
    </Panel>
  );
}

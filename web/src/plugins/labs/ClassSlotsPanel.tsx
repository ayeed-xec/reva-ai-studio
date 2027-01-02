import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Dialog, DialogActions } from '../../ui/Dialog';
import { Field, Select, TextInput } from '../../ui/Field';
import { useToasts } from '../../ui/toasts';
import { classSlotsQuery, createClassSlot, type BatchChoice, type ClassSlot } from './api';
import { batchName, describeSlot, formatPeriod, isRunning, nextFullHour } from './labels';
import { useBatchChoices, useManagesBatches } from './useLabRights';
import { fromStudioInput, toStudioInput } from '../../ui/formatDate';

const twoHours = 2 * 60 * 60 * 1000;

function NewClassSessionForm({ batches, onClose }: { batches: readonly BatchChoice[]; onClose: () => void }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const [name, setName] = useState('');
  const [chosen, setChosen] = useState('');
  const [startsAt, setStartsAt] = useState(() => toStudioInput(nextFullHour(new Date())));
  const [endsAt, setEndsAt] = useState(() => toStudioInput(new Date(nextFullHour(new Date()).getTime() + twoHours)));
  const batchId = chosen !== '' ? chosen : batches.length === 1 ? (batches[0]?.id ?? '') : '';
  const create = useMutation({
    mutationFn: () =>
      createClassSlot({
        name: name.trim(),
        cohort_id: batchId,
        starts_at: fromStudioInput(startsAt),
        ends_at: fromStudioInput(endsAt),
      }),
    onSuccess: async (slot) => {
      show(`Added class session ${describeSlot(slot)}.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: classSlotsQuery.queryKey });
      onClose();
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    create.mutate();
  }

  function moveStart(value: string) {
    setStartsAt(value);
    if (value !== '') {
      setEndsAt(toStudioInput(new Date(Date.parse(fromStudioInput(value)) + twoHours)));
    }
  }

  return (
    <form aria-label="New class session" onSubmit={submit} className="flex flex-col gap-5">
      <div className="grid gap-4 sm:grid-cols-2">
        <Field label="Batch">
          {(control) => (
            <Select
              {...control}
              required
              value={batchId}
              onChange={(event) => {
                setChosen(event.target.value);
              }}
              options={[{ value: '', label: 'Choose a batch' }, ...batches.map((item) => ({ value: item.id, label: item.name }))]}
            />
          )}
        </Field>
        <Field label="Session name" hint="For example Y3 Batch 1, Thursday lab.">
          {(control) => (
            <TextInput
              {...control}
              required
              value={name}
              onChange={(event) => {
                setName(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Starts">
          {(control) => (
            <TextInput
              {...control}
              required
              type="datetime-local"
              value={startsAt}
              onChange={(event) => {
                moveStart(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Ends" hint="Two hours after the start unless you change it.">
          {(control) => (
            <TextInput
              {...control}
              required
              type="datetime-local"
              value={endsAt}
              onChange={(event) => {
                setEndsAt(event.target.value);
              }}
            />
          )}
        </Field>
      </div>
      {create.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {create.error.message}
        </p>
      )}
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button type="submit" variant="primary" disabled={create.isPending}>
          {create.isPending ? 'Adding the class session' : 'Add class session'}
        </Button>
      </DialogActions>
    </form>
  );
}

const sessionsShown = 3;

function Session({ slot, batch }: { slot: ClassSlot; batch: string }) {
  return (
    <li className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 py-3">
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="text-base font-medium text-ink">{slot.name}</span>
        <span className="flex flex-wrap gap-x-4 text-sm text-muted">
          <span>{batch}</span>
          <span>{formatPeriod(slot.starts_at, slot.ends_at)}</span>
        </span>
      </div>
      {isRunning(slot, new Date()) ? (
        <ButtonLink to={`/teaching/class-sessions/${slot.id}/live`} aria-label={`Open live view of ${slot.name}`}>
          Open live view
        </ButtonLink>
      ) : (
        <span className="text-sm text-muted">Opens when the session starts</span>
      )}
    </li>
  );
}

function UpcomingSessions({ batches }: { batches: readonly BatchChoice[] }) {
  const slots = useQuery(classSlotsQuery);
  const names = new Map(batches.map((batch) => [batch.id, batch.name]));
  const row = (slot: ClassSlot) => <Session key={slot.id} slot={slot} batch={batchName(names, slot.cohort_id)} />;
  return (
    <QueryStatus query={slots} loading="Loading class sessions" failure="Class sessions could not be loaded">
      {(list) =>
        list.length === 0 ? (
          <p className="text-sm text-muted">None coming up. Add one when students will run a lab together in class.</p>
        ) : (
          <>
            <ul aria-label="Upcoming class sessions" className="flex flex-col divide-y divide-line">
              {list.slice(0, sessionsShown).map(row)}
            </ul>
            {list.length <= sessionsShown ? null : (
              <details className="text-sm">
                <summary className="cursor-pointer font-medium text-ink">
                  {`${String(list.length - sessionsShown)} later`}
                </summary>
                <ul aria-label="Later class sessions" className="flex flex-col divide-y divide-line">
                  {list.slice(sessionsShown).map(row)}
                </ul>
              </details>
            )}
          </>
        )
      }
    </QueryStatus>
  );
}

export function ClassSessions() {
  const batches = useBatchChoices();
  const managesBatches = useManagesBatches();
  const [adding, setAdding] = useState(false);
  const list = batches.data ?? [];
  return (
    <section aria-label="Class sessions" className="flex flex-col gap-2 rounded-lg bg-bg px-6 py-5 shadow-cell">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-md font-medium tracking-tight text-ink">Class sessions</h2>
        {list.length === 0 ? null : (
          <Button
            onClick={() => {
              setAdding(true);
            }}
          >
            New class session
          </Button>
        )}
      </div>
      <QueryStatus query={batches} loading="Loading your batches" failure="Your batches could not be loaded">
        {(known) =>
          known.length === 0 ? (
            <p className="text-sm text-muted">
              {managesBatches
                ? 'No batches exist yet, so there is nothing to schedule. Create a batch on the Batches page first.'
                : 'You do not teach any batch yet, so there is nothing to schedule. The AI Lab administrators add you to your batches.'}
            </p>
          ) : (
            <UpcomingSessions batches={known} />
          )
        }
      </QueryStatus>
      {adding ? (
        <Dialog
          title="New class session"
          wide
          onClose={() => {
            setAdding(false);
          }}
        >
          <NewClassSessionForm
            batches={list}
            onClose={() => {
              setAdding(false);
            }}
          />
        </Dialog>
      ) : null}
    </section>
  );
}

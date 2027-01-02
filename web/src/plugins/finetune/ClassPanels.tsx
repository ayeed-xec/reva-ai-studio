import { useRights } from '../../shell/useRights';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Field, Select } from '../../ui/Field';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import {
  clockTime,
  closeLabWindow,
  gigabytes,
  labWindowsKey,
  labWindowsQuery,
  openLabWindow,
  optionsKey,
  taughtBatchesQuery,
  type ClassOptions,
} from './api';

const WINDOW_LENGTHS = [30, 60, 90, 120, 180];

export function ClassStatus({ options }: { options: ClassOptions }) {
  const share = `${String(options.gpu_shares)} shares of ${String(options.slice_memory_gib)} GB`;
  return (
    <div className="flex flex-col gap-4">
      <KpiRow>
        <Kpi
          label="Minutes left today"
          value={`${String(options.minutes_left)} of ${String(options.daily_minutes)}`}
          progress={{ value: options.minutes_left, max: options.daily_minutes }}
        />
        <Kpi label="Waiting in the class queue" value={String(options.queue.waiting)} />
        <Kpi label="Training now" value={String(options.queue.training)} detail={`on ${share}`} />
        <Kpi label="Longest run" value={`${String(options.run_minutes)} min`} />
      </KpiRow>
      {options.lab_windows.map((window) => (
        <p key={window.id} role="status" className="rounded-box bg-info-bg px-4 py-3 text-sm text-info">
          Lab window for {window.batch} until {clockTime(window.ends_at)}: runs from your batch go first.
        </p>
      ))}
      <p className="text-sm text-muted">
        Runs start in the order they were queued. Each may use up to {gigabytes(options.budget_mib)} of memory. Minutes
        come back at midnight.
      </p>
    </div>
  );
}

function OpenWindowForm() {
  const rights = useRights();
  const batches = useQuery({ ...taughtBatchesQuery(rights.everywhere('people.manage_cohorts')), enabled: rights.loaded });
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const [batch, setBatch] = useState('');
  const [minutes, setMinutes] = useState('90');
  const open = useMutation({
    mutationFn: (window: { batch: string; minutes: number }) => openLabWindow(window.batch, window.minutes),
    onSuccess: async (_, window) => {
      show(`Lab window open for ${String(window.minutes)} minutes. Runs from that batch now go first.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: labWindowsKey });
      await queryClient.invalidateQueries({ queryKey: optionsKey });
    },
  });
  return (
    <QueryStatus query={batches} loading="Loading the batches you teach" failure="Your batches could not be loaded">
      {({ cohorts }) => {
        const chosen = batch === '' ? (cohorts.at(0)?.id ?? '') : batch;
        function submit(event: FormEvent<HTMLFormElement>) {
          event.preventDefault();
          open.mutate({ batch: chosen, minutes: Number(minutes) });
        }
        return cohorts.length === 0 ? (
          <p className="text-sm text-muted">You teach no batches. Lab windows are opened for a batch you teach.</p>
        ) : (
          <form
            aria-label="Open a lab window"
            onSubmit={submit}
            className="grid items-end gap-4 sm:grid-cols-[minmax(0,1fr)_12rem_auto]"
          >
            <Field label="Batch">
              {(control) => (
                <Select
                  {...control}
                  value={chosen}
                  options={cohorts.map((cohort) => ({ value: cohort.id, label: cohort.name }))}
                  onChange={(event) => {
                    setBatch(event.target.value);
                  }}
                />
              )}
            </Field>
            <Field label="For">
              {(control) => (
                <Select
                  {...control}
                  value={minutes}
                  options={WINDOW_LENGTHS.map((length) => ({ value: String(length), label: `${String(length)} minutes` }))}
                  onChange={(event) => {
                    setMinutes(event.target.value);
                  }}
                />
              )}
            </Field>
            <Button type="submit" disabled={open.isPending}>
              {open.isPending ? 'Opening' : 'Open lab window'}
            </Button>
            {open.error === null ? null : (
              <p role="alert" className="text-sm font-medium text-err sm:col-span-full">
                {open.error.message}
              </p>
            )}
          </form>
        );
      }}
    </QueryStatus>
  );
}

export function LabWindowsPanel() {
  const windows = useQuery(labWindowsQuery);
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const close = useMutation({
    mutationFn: closeLabWindow,
    onSuccess: async () => {
      show('Lab window closed. Runs go in queue order again.', 'ok');
      await queryClient.invalidateQueries({ queryKey: labWindowsKey });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  return (
    <Panel
      title="Lab windows"
      description="During a lab window, fine-tune runs from the batch go ahead of other students in the class queue."
    >
      <div className="flex flex-col gap-5">
        <OpenWindowForm />
        <QueryStatus query={windows} loading="Loading lab windows" failure="Lab windows could not be loaded">
          {({ windows: list }) =>
            list.length === 0 ? (
              <p className="text-sm text-muted">No lab window is open. Open one at the start of a lab session.</p>
            ) : (
              <Table
                caption="Open and planned lab windows"
                rows={list}
                rowKey={(window) => window.id}
                columns={[
                  { header: 'Batch', cell: (window) => window.batch },
                  { header: 'From', cell: (window) => clockTime(window.starts_at) },
                  { header: 'Until', cell: (window) => clockTime(window.ends_at) },
                  {
                    header: 'Action',
                    cell: (window) => (
                      <ConfirmButton
                        size="sm"
                        disabled={close.isPending}
                        title={`Close the lab window for ${window.batch}?`}
                        detail="Students in this batch can no longer start runs in it."
                        confirm="Close the window"
                        danger
                        onConfirm={() => {
                          close.mutate(window.id);
                        }}
                      >
                        Close
                      </ConfirmButton>
                    ),
                  },
                ]}
              />
            )
          }
        </QueryStatus>
      </div>
    </Panel>
  );
}
